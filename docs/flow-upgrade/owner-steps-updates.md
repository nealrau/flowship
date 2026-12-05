# Owner steps for updates

What only you can do to turn the update system on. Nothing here has been done for you: GitHub Actions are off for the repository (D92), and the workflows have never run.

## The idea in four lines

- There are **two update keys**. The **Stable key** signs releases. The **Dev key** signs dev builds. FlowShip trusts the Stable key for stable versions and the Dev key only for dev versions (`0.2.0-dev.7`), so nothing built from the `dev` branch can ever pass as a release.
- The Stable key lives in a GitHub **Environment** called `release` that only `master` can use, and that waits for your approval each time. The Dev key lives in an Environment called `dev-release` that only `dev` can use.
- A stable build is only ever a **draft**. Publishing it is your approval, because installed apps read the latest published release and skip drafts.
- Every Mac build is signed with a **stable signing identity**, never ad hoc. Releases use the release identity (Developer ID, or the project's self-signed certificate). Dev builds use **their own certificate**, which code pushed to `dev` is allowed to use, so it can never sign an app that macOS treats as the released FlowShip.

## 1. Turn Actions on

1. Open the repository on GitHub, then Settings, Actions, General.
2. Under "Actions permissions" choose "Allow all actions and reusable workflows" (or allow `actions/*`, `pnpm/*`, `Swatinem/*` and `tauri-apps/*`; those are the only ones the workflows use).
3. Under "Workflow permissions" choose "Read repository contents and packages permissions". The workflows ask for more only where they need it.
4. Under "Fork pull request workflows", keep "Require approval for all outside collaborators". The release workflows have no `pull_request` trigger, so a pull request from a fork cannot reach a secret in any case.

## 2. The Stable key (you already have it)

The public half is in `apps/desktop/src-tauri/tauri.conf.json` and in every FlowShip in people's hands. The private half is the key you signed v0.1.0 with. **Keep using it as the Stable key.** Nothing has to change for the apps already installed: they trust it, they keep trusting it, and the next stable release is signed with it.

Put it in the `release` Environment (step 4), not in the repository's plain secrets. Keep a copy somewhere safe: if it is lost, nobody can ever receive an update signed by another key, because an app only trusts the keys built into it.

When you sign a release **by hand** (as for v0.1.0), sign with the version, or the apps now refuse it:

```
pnpm --filter @flowship/desktop tauri signer sign --app-version X.Y.Z -f /path/to/stable.key FlowShip.app.tar.gz
```

The CI build does this by itself (Tauri 2.13 writes the version into the signature), and the workflow checks it did.

## 3. Make the Dev key (new)

```
pnpm --filter @flowship/desktop tauri signer generate -w ~/.tauri/flowship-dev.key
```

It prints a public key. Put that public key in `brand.json`, as `"pubkey"` inside `channels.dev` (next to the dev `manifest`), and commit it. Until it is there, apps do not trust dev builds at all, and the dev workflow's manifest check fails with a message that says so. The private key goes in the `dev-release` Environment (step 4). It must not be the same key as the Stable one; `scripts/check-release-workflows.mjs` fails if it is.

How this reaches people without breaking updates: FlowShip 0.1.2 and older trust only the Stable key, and they will go on taking stable releases signed with it. The first stable release built with this change carries the Dev key's public half inside it, so from then on those apps accept dev builds when their owner switches to the Dev channel. An old app on the Dev channel simply sees no dev update until it has taken that stable release.

## 4. Delete old secrets, create the two Environments, set the secrets

### 4a. First, delete any repository-level signing secret

An earlier version of these workflows read the update key from the repository's ordinary secrets. If it is still there, a workflow on **any** branch can read it, and the whole two-key design is void. Delete every one of these, if present:

GitHub, the repository, Settings, "Secrets and variables", Actions, the **Repository secrets** list (not "Environment secrets"): delete `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, `TAURI_DEV_SIGNING_PRIVATE_KEY`, `TAURI_DEV_SIGNING_PRIVATE_KEY_PASSWORD`, and every secret whose name starts with `APPLE_`, `SELFSIGNED_` or `DEVCHANNEL_`. Also look at "Organization secrets" if the repository belongs to an organization (Settings, Secrets and variables, Actions, at the top: organization secrets that this repository can use).

Check afterwards (names only, values are never shown). Both lists must show none of those names:

```
gh secret list --repo nealrau/flowship | grep -E 'TAURI|APPLE_|SELFSIGNED_|DEVCHANNEL_' && echo "STILL THERE: delete it" || echo "none left"
gh secret list --env release --repo nealrau/flowship       # the Environment's own secrets: the names here are the right place
gh secret list --env dev-release --repo nealrau/flowship
```

If the Stable key was ever a repository secret **and** a workflow ran, treat the key as exposed. No workflow has run so far (Actions were off, D92), so the key you have is fine; if you are not sure, say so and we plan a key change (not built yet, see the end of this page).

### 4b. Create the Environments

GitHub, repository Settings, Environments, "New environment".

**`release`** (stable builds):
- "Required reviewers": add yourself. Every stable build now waits for you to press "Approve and deploy" on the run. The Mac and the Windows build each ask once.
- "Deployment branches and tags": "Selected branches and tags", add `master`. Nothing else, no tags.
- Environment secrets:

| Name | What it is |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | The Stable key (the whole private key file text). Required. |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Its password, if it has one. |
| `SELFSIGNED_CERTIFICATE`, `SELFSIGNED_CERTIFICATE_PASSWORD`, `SELFSIGNED_IDENTITY` | The project's self-signed signing certificate (step 5): all three together. |
| `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY` | Developer ID: all three together. When all three exist they are used instead of the self-signed set. |
| `APPLE_API_ISSUER`, `APPLE_API_KEY`, `APPLE_API_KEY_P8` | Notarization. **Required whenever the Developer ID set exists**: a build signed with Developer ID but not notarized is blocked by Gatekeeper on first open, so the build stops early and names what is missing. After the build it also checks that the notarization ticket is stapled to the app (`xcrun stapler validate`). Not used with the self-signed set. |

**A release signed with the self-signed certificate is not notarized.** Whoever downloads it must allow it once: open it, and when macOS says it cannot be checked for malware, go to System Settings, Privacy and Security, scroll to the message about FlowShip and press "Open Anyway". Updates after that are not affected: they replace the app from inside FlowShip and macOS does not ask again. Only a Developer ID (with notarization) removes this step.

**`dev-release`** (dev builds):
- No reviewers needed.
- "Deployment branches and tags": "Selected branches and tags", add `dev`.
- Environment secrets: `TAURI_DEV_SIGNING_PRIVATE_KEY`, `TAURI_DEV_SIGNING_PRIVATE_KEY_PASSWORD` (the Dev key), and `DEVCHANNEL_CERTIFICATE`, `DEVCHANNEL_CERTIFICATE_PASSWORD`, `DEVCHANNEL_IDENTITY` (the dev signing certificate, step 5). **Never** put the Developer ID or the release self-signed certificate here: the workflow does not read them, and the checker fails if it does.

Only a job that names an Environment, from a branch the Environment allows, can read an Environment's secrets.

Three optional repository variables (Settings, Secrets and variables, Actions, Variables). The first two are off unless set to `true`:

| Variable | What it does |
|---|---|
| `DEV_CHANNEL_PUBLISH` | `true`: Dev builds are published by themselves (as prereleases) and the `dev-channel` release is moved to them. **Until you set it, Dev builds are drafts** that nobody can download. |
| `MCP_REGISTRY_PUBLISH` | `true`: Flow's MCP server is listed in the MCP Registry after you publish a release. |
| `FLOWSHIP_CLOUD_URL` | The address of the cloud service (accounts and Premium) that both release workflows build into the app. Leave it unset to use `https://api.flowship.figmentimaginative.com`. Set it only to point builds at another service. It must be https. |

## 5. The signing identities

The release jobs stop with a plain message when no complete set exists (and say which secrets are missing), instead of shipping an ad hoc build. A set is complete only as a whole: certificate, password and identity of the same set. A Developer ID certificate is never paired with the self-signed identity.

**Releases** use one of:

- **Developer ID** (best: permissions survive updates and the Keychain's "Always Allow" survives updates too, so no password prompt after an update): the `APPLE_*` secrets above. Notarization switches on with them.
- **The project's self-signed certificate** (D51, the same one v0.1.0 was signed with, so people's permissions carry over): the one `scripts/dev-cert.sh` makes. Export it once and store it:
  ```
  security export -k ~/Library/Keychains/flowship-dev.keychain-db -t identities -f pkcs12 -P "<a password you choose>" -o flowship.p12
  base64 -i flowship.p12 | pbcopy      # paste into SELFSIGNED_CERTIFICATE
  ```
  `SELFSIGNED_CERTIFICATE_PASSWORD` is the password you chose, and `SELFSIGNED_IDENTITY` is `FlowShip Local Development`. Delete `flowship.p12` afterwards. With this identity macOS keeps the permissions across updates, and the Keychain asks once per new build.

**Dev builds** use a **separate self-signed certificate**. Make it once (it only has to be a code-signing certificate; nothing else is needed):

```
mkdir dev-cert && cd dev-cert
cat > cert.cnf <<'CNF'
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = FlowShip Dev Channel
[ext]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
CNF
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -keyout key.pem -out cert.pem -config cert.cnf
/usr/bin/openssl pkcs12 -export -inkey key.pem -in cert.pem -name "FlowShip Dev Channel" -out devchannel.p12 -passout "pass:<a password you choose>"
base64 -i devchannel.p12 | pbcopy      # paste into DEVCHANNEL_CERTIFICATE
```

`DEVCHANNEL_CERTIFICATE_PASSWORD` is the password you chose, and `DEVCHANNEL_IDENTITY` is `FlowShip Dev Channel`. Delete the folder afterwards.

**What this choice means, plainly.** To macOS, a dev build and a release are two different apps, even though they share a name and bundle id, because they are signed by different certificates. The reason is safety: whoever can push to `dev` can sign with the dev certificate, and macOS must not accept that as FlowShip's own identity, because FlowShip's permissions and its Keychain item are tied to the release identity.

- Someone who switches from Stable to Dev (or back) gets macOS's permission questions once for the other identity (microphone, accessibility and the rest), and one Keychain password prompt the first time that build reads the stored key. Switching back does not undo the first channel's approvals, so each side asks once.
- Someone who stays on one channel: with a Developer ID release, no prompt after an update. With the self-signed release certificate or the dev certificate, one Keychain prompt per new build (the goal is at most one password prompt per install), and permissions are kept.
- The alternative is to sign dev builds with the release identity (put the release certificate in `dev-release` under the `DEVCHANNEL_*` names). Then switching channels asks nothing new. The cost: any code pushed to `dev` can sign an app that macOS treats as the released FlowShip, with its permissions and its Keychain access. That is the risk the separate certificate removes. Only choose it if `dev` is writable by you alone.

**Telling the signing check which identities are yours.** `scripts/check-signing.sh --app <app> --channel stable|dev` compares the built app's signature with `scripts/signing-identity.txt`, a file of public values you commit (both are in the repository). Release builds (`--channel stable`, the default) expect `team-id=` (the 10 character Apple team id, after you get a Developer ID: shown in your Apple developer account under Membership details, or by `codesign -dvv FlowShip.app 2>&1 | grep TeamIdentifier`) or `certificate-sha1=` (for the self-signed release certificate). Dev builds (`--channel dev`) expect `dev-certificate-sha1=`, and fail with a plain message while that line is empty. After you make the "FlowShip Dev Channel" certificate, print its SHA-1 and put it on that line:

```
/usr/bin/openssl x509 -in dev-cert/cert.pem -noout -fingerprint -sha1 | sed 's/.*=//' | tr -d ':' | tr 'A-F' 'a-f'
# or, from a keychain that holds it:  security find-certificate -c "FlowShip Dev Channel" -Z
```

The same for the **release** certificate (the self-signed one that signs releases, `FlowShip Local Development`), so you can confirm what goes after `certificate-sha1=` before the first run (a value that does not match would fail every release):

```
security find-certificate -c "FlowShip Local Development" -Z ~/Library/Keychains/flowship-dev.keychain-db | awk '/SHA-1/{print tolower($NF)}'
# or from the file you exported:
/usr/bin/openssl pkcs12 -in flowship.p12 -nokeys -clcerts | /usr/bin/openssl x509 -noout -fingerprint -sha1 | sed 's/.*=//' | tr -d ':' | tr 'A-F' 'a-f'
```

Each prints 40 hex characters. (Do this before deleting the `dev-cert` folder. The value is public: it names the certificate, it is not a secret.) The build runs that check on the built app and fails if its signature would make macOS treat each update as a new app, or if a dev build is signed by anything but the dev certificate. I could not run a real signed build here, so how a runner imports a self-signed certificate is untested: if the first run fails at the signing step, the error says what the runner could not do.

## 6. The first run

1. Merge a pull request into `master` that bumps `version` in `apps/desktop/package.json`. "Release (stable)" starts and waits for your approval (step 4). Approve it.
2. When it ends green there is a draft release `vX.Y.Z` on the Releases page, with the macOS download, `SHA256SUMS.txt`, the update files (`.app.tar.gz`, `.sig`, `latest.json`), the Windows installer, and attestations for each file. The files were checked (signatures against the bytes of each file, exact addresses, the installer's exact name) **before** the extras were added. If a check fails, the failed draft is **deleted** by the workflow (it was a draft nobody could download; the run's summary says what was deleted and why, and the log of the failed job says what went wrong): fix the cause and run the workflow again. A published release is never touched.
3. For the Dev channel, push to `dev`. "Release (dev channel)" builds the release as a **draft** that nobody can download and checks the update files, the app's signature and the attestation. **Dev builds are published by themselves only after you set the repository variable `DEV_CHANNEL_PUBLISH` to `true`. Until then they are drafts** (the job's summary says so). With the variable set, it makes the build public as a prerelease and moves the `dev-channel` release to it; mark the `dev-channel` release as a prerelease if GitHub offers it as "latest" (the workflow stops with a message if it is a normal release, because `releases/latest` must never point at it). A build that fails any check is deleted by the workflow, so a build that did not pass is never downloadable. **Make your first disk image on the Dev channel**: the disk image's window styling runs a Finder script on the hosted runner, which can time out, so open the Dev disk image on a Mac before you rely on it for a stable release.

Pushing a tag does nothing, and starting the workflow by hand from any branch other than `master` (or `dev` for the dev workflow) does nothing.

## 7. Publish a stable release

A draft is invisible to every installed app. Publishing it is your approval.

1. Releases, open the draft, read the notes, and download the DMG to try it if you like.
2. Click "Edit", keep "Set as the latest release" checked, and click "Publish release". Or: `gh release edit vX.Y.Z --draft=false --latest`.
3. From that moment `releases/latest/download/latest.json` names this version, and installed apps on the Stable channel start downloading it. Dev users get it too if it is newer than their dev build.

A published release is never changed by the workflows: they stop if a version already has one. If something is wrong with a published release, bump the version and ship a new one.

To pull a release back, do both of these:

1. Switch it to "Save draft" (or `gh release edit vX.Y.Z --draft=true`). `releases/latest` then returns the previous published release.
2. **Delete the release's files**, or delete the release itself. Do not keep a pulled-back release as a draft with its files: the files are signed with the Stable key, and anything that can write to a release (see the end of this page) could publish them again. A bad version whose files are gone cannot come back; ship the fix as a new version.

Apps that already downloaded the bad one install it only when their user clicks "Reload to update", and put the previous version back if it does not start.

## 8. Check a download

Anyone can prove that a file came from this repository's workflow:

```
gh attestation verify FlowShip-mac-arm64.dmg --repo nealrau/flowship
```

It needs the GitHub CLI (`gh`) 2.49 or newer, and the repository public (attestations on private repositories need a paid plan). It prints the workflow, the commit, and the runner that built the file. Also compare the file with `SHA256SUMS.txt`:

```
shasum -a 256 -c SHA256SUMS.txt
```

## 9. Try a real update (check 15.6)

1. Install the previous release, for example v0.1.2.
2. Publish a newer draft (step 7).
3. In the installed app: Settings, Updates, "Check now". It downloads, and "Reload to update" appears in the window and the menu bar menu. Click it.
4. FlowShip relaunches into the new version. Settings, Updates shows the new number.
5. **Quit early, and what each way of leaving does.** Install an update, press Reload, and leave FlowShip within about fifteen seconds. Each time open FlowShip again afterwards and look at Settings, Updates:
   - **Quit from the menu bar menu** (a normal exit): it must stay the new version, with no "update undone" notice, and the version is not marked as bad.
   - **Restart the Mac** (macOS asks FlowShip to quit): the same question as the logout case just below.
   - **Log out of the Mac 5 seconds after an update, log in again, and check which version runs.** We cannot tell from here whether a logout reaches FlowShip as a quit with an exit code, which is the only request that confirms a new version. If it does, the new version stays. If it does not, macOS ends the new version before it confirmed, and the watchdog may roll back to the previous version and show the "update undone" notice. Write down which of the two you see: if it is the rollback, a quit that carries no exit code has to count too (tell the lead).
   - **Force quit or `kill -9`** (a crash as far as FlowShip can tell) within the first 15 seconds, until the new version has confirmed itself: it counts as a failed start. Expect the previous version to come back by itself within about a minute, with the "update undone" notice, and that version is not offered again until a newer one exists. After the first 15 seconds a force quit leaves the new version in place.
   - **A new version that is slow or stuck while starting** (for example a very long first-run migration, or a Keychain prompt left unanswered for more than a minute): the watchdog stops exactly that process, which recorded its process id at the first moment of its start, and puts the previous version back; FlowShip is running again after the rollback and says what happened. Try it by pausing the new process (`kill -STOP <pid>`) right after pressing Reload.
   - **A crash while starting** (for example a build that panics): same as a force quit in the first seconds. Expect the previous version and the notice.
6. **A published release is never touched.** Re-run "Release (stable)" by hand for a version that is already published (Actions, Run workflow, branch `master`): the build step must stop with "already published" and the release must be unchanged. Pushing a `v*` tag must start nothing.
7. **The safety net.** On the Dev channel, push a build you know cannot start (for example a branch where `main` panics) and watch FlowShip put the previous version back and say so.
8. **The two keys.** Sign a package with the Dev key, announce it as a stable version in a copy of `latest.json`, and check that FlowShip refuses it ("the signature was made by a different key").
9. **The install window.** Do this first on the Dev channel (the styling runs a Finder script on the hosted runner, which can time out; `TAURI_BUNDLER_DMG_IGNORE_CI` is set in both workflows so the runner does not skip it): download the Dev disk image from the workflow's draft, and open it. A local build on a Mac works too: build the disk image on a Mac (the lead's command: `sh scripts/heavy.sh sh -c 'cd apps/desktop && pnpm tauri build --bundles dmg --config "{\"bundle\":{\"createUpdaterArtifacts\":false}}"'`; the file lands in `target/release/bundle/dmg/FlowShip_<version>_aarch64.dmg`). Open it on a Retina screen, in light and in dark appearance: FlowShip on the left over its grey name plate, Applications on the right, the arrow between, the sharp 2x background (a blurry one means Finder took the 1x image: point `bundle.macOS.dmg.background` at `dmg/background.png` and tell the lead), and the volume and the app both called FlowShip. The window size, the two icon positions and the background come from the art (`packages/art/src/install-window.ts`) through `scripts/check-install-window.mjs`; Tauri's DMG tool sets the icon size itself, so look at the icons' size against the plates. The one thing no script can tell: whether this Tauri version accepts a `.tiff` background (its schema lists png, jpg and gif). If the build refuses it or Finder shows no picture, use `dmg/background.png`.
10. **The Windows installer (not yet tried on a Windows PC).** After the first stable draft, look at its files: one `FlowShip_<version>_x64-setup.exe` with its `.sig`, and in `latest.json` exactly four entries: `darwin-aarch64-app` and `darwin-aarch64` (both naming the `.app.tar.gz`) and `windows-x86_64-nsis` and `windows-x86_64` (both naming that installer). The app reads the `-app` and `-nsis` ones first; if `tauri-action` does not write `darwin-aarch64-app` the first run fails the check, which says so. The workflow already refuses to finish the draft otherwise (`scripts/verify-update-manifest.mjs --windows`).
11. **A failed check leaves nothing to publish by mistake.** On a branch, break a check on purpose (for example make the Windows job skip its installer) and run the stable workflow: expect a red run, no extras (`SHA256SUMS.txt`, the stable-named disk image) added, and the failed draft gone from the Releases page, with the run's summary saying it was deleted and why. Then fix it and run again: the new draft is a clean one.

## Actions and versions used

Pinned by major version tag, the same ones the repository's own `ci.yml` uses. Not pinned by commit, because commit hashes cannot be looked up from this network (a recorded suggested session). The checker only allows these actions at exactly these versions, and fails on anything else, or on a branch name instead of a version:

- `actions/checkout@v7`, `pnpm/action-setup@v6`, `actions/setup-node@v6`, `Swatinem/rust-cache@v2`: as in `ci.yml`.
- `tauri-apps/tauri-action@v1`: kept from the workflows that were already there.
- `actions/attest-build-provenance@v4`: new. A web search shows v4.1.0 as the newest release (it is a wrapper over `actions/attest`).

This network cannot reach GitHub, so none of these tags was checked against GitHub itself. **The first run will show whether a tag is wrong.** If one is, the job fails at its first step, "Set up job", with a message that begins "Unable to resolve action" and ends "unable to find version", naming the action and the tag that is wrong. The fix is to change that tag in both workflows and in `scripts/check-release-workflows.mjs` (the `APPROVED_ACTIONS` list). Also not confirmed: the exact current `tauri-action` release. Dependabot (`github-actions` ecosystem) can propose bumps once Actions are on, and a pin by commit is worth doing when the network allows it.

## What is still true after all this

- **Who can push to `dev` can build with the Dev key and the dev certificate**, so a dev build can carry anything: that is what the Dev channel is. A dev build can never be accepted as a release (the apps will not trust the Dev key for a stable version), and cannot pass as the released FlowShip to macOS (its own certificate). Keep write access to the repository to people you trust, and apply the ruleset for `dev` that blocks force pushes and deletions of the branch: the lead adds `.github/rulesets/dev.json`; apply it like the master one, with `gh api -X POST repos/nealrau/flowship/rulesets --input .github/rulesets/dev.json` (or Settings, Rules, Rulesets, "New ruleset", "Import a ruleset"). Do not add a rule that requires approval for `dev` pushes unless you want it; dev is meant to move fast.
- **What a hostile change on `dev` still can do.** A workflow changed on `dev` gets a token that can write to every release. It cannot sign anything new with the Stable key, so it cannot make an app install a build that the Stable key did not sign for that exact version. But it can copy files the Stable key **already signed** into a published release, or mark a release as latest, and apps install that if its version is newer than theirs. The concrete case: you pull a bad release back to a draft and leave its files, and code on `dev` publishes them again. That is why step 7 says to delete a pulled-back release's files. It also could delete or overwrite releases (a nuisance, not an install of unsigned code).
- There is one Stable key and one Dev key. Replacing a Stable key people already trust would need a build that trusts a list of keys; that is not built (a suggested session).
