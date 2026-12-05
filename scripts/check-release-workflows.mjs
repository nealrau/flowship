#!/usr/bin/env node
// Proves, by parsing the workflow files, what the release workflows promise (idea 15, check 15.5):
//   - triggers: only what each workflow expects. No pull_request or workflow_run (a fork never reaches a
//     secret), no tag trigger (a tag cannot re-release a version), and every job checks the branch it runs on
//   - permissions: read-only at the top, an explicit least set for every job, write access only where a job
//     really creates or uploads a release, id-token and attestations only where something is attested
//   - releases: the only thing that creates a release is one tauri-action step, as a draft for Stable and as a
//     prerelease for Dev; nothing edits, publishes, deletes or reaches a release through the API; a job looks
//     at the release before it uploads and stops when it is already published
//   - two keys: the Stable update key is used only in release.yml, by the step that builds, in a job that runs
//     in the "release" Environment (which the owner protects); the Dev key only in dev-release.yml, in the
//     "dev-release" Environment; each workflow checks its manifest against its own key
//   - secrets: none at workflow or job level, none in a run script; each is given only to the step that uses it
//   - signing: a stable Mac identity, no ad hoc fallback, one complete set and never a mix, a dev build signed with
//     its own certificate (never the release one), the App Store Connect key removed after the build, and the
//     built app checked
//   - a Developer ID build must be notarized: the whole notarization set is required, and the stapled ticket is checked
//   - a dev build is a draft nobody can download until every check has passed; one that fails is deleted, and while
//     nothing publishes Dev builds only the newest dev draft is kept (the cleanup can only ever touch drafts whose
//     names are dev versions)
//   - a stable draft that fails is deleted, never kept under another title; a published release is never touched
//   - the update manifest names darwin-aarch64, windows-x86_64 and windows-x86_64-nsis when the Windows build runs, and
//     the manifest check also opens the folder of files (--windows): exactly one *_x64-setup.exe with its .sig, named
//     by the manifest's nsis entry
//   - signed update files and an attestation of every file; the Windows build joins when its config exists
//   - standard runners only; every third-party action is on a short approved list and pinned to a version
//   - the manifests in brand.json and tauri.conf.json are the ones the workflows publish
//
//   node scripts/check-release-workflows.mjs
//
// It then runs each rule against a deliberately broken copy of the files, so a rule that stopped working
// would be noticed here instead of silently passing. Needs ruby (for its YAML parser), which macOS and the
// GitHub runners have.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { problemsWithWindows } from './verify-update-manifest.mjs';

const repo = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const read = (path) => readFileSync(join(repo, path), 'utf8');

const STANDARD_RUNNERS = new Set(['ubuntu-latest', 'macos-latest', 'windows-latest']);
// The versions ci.yml uses are the ones the release workflows use. This network cannot reach GitHub, so a tag that does not
// exist shows up on the first real run (the job fails at "Set up job" with: "Unable to resolve action ..., unable to find
// version ..."); docs/flow-upgrade/owner-steps-updates.md says so.
const APPROVED_ACTIONS = new Map([
  ['actions/checkout', 'v7'],
  ['actions/setup-node', 'v6'],
  ['pnpm/action-setup', 'v6'],
  ['Swatinem/rust-cache', 'v2'],
  ['tauri-apps/tauri-action', 'v1'],
  ['actions/attest-build-provenance', 'v4'],
]);
const SECRET_STEPS = [/tauri-apps\/tauri-action@/, /^Stop early/, /^Write the App Store Connect key/];

/** Parses YAML with Ruby's Psych. The key `on` comes back as `true` (YAML 1.1), which is handled below. */
export function parseYaml(text) {
  const out = execFileSync('ruby', ['-ryaml', '-rjson', '-e', 'puts JSON.generate(YAML.safe_load(STDIN.read, aliases: false))'], { input: text, encoding: 'utf8' });
  return JSON.parse(out);
}

const triggersOf = (wf) => wf.on ?? wf.true ?? {};
const stepsOf = (job) => job.steps ?? [];
/** A script without its comment lines: a rule is satisfied by what runs, never by a comment about it. */
const code = (run) => String(run ?? '').split('\n').filter((line) => !/^\s*#/.test(line)).join('\n');
const isRun = (step, re) => typeof step.run === 'string' && re.test(code(step.run));
const secretsIn = (value) => [...JSON.stringify(value ?? '').matchAll(/secrets\.([A-Za-z0-9_]+)/g)].map((m) => m[1]);
const asArray = (v) => (Array.isArray(v) ? v : v == null ? [] : [v]);

/** Everything wrong with one workflow. `kind` is 'stable' or 'dev'. */
export function problems(text, kind) {
  const out = [];
  const fail = (why) => out.push(why);
  let wf;
  try {
    wf = parseYaml(text);
  } catch (e) {
    return [`does not parse as YAML: ${String(e.message).split('\n')[0]}`];
  }
  const branch = kind === 'stable' ? 'master' : 'dev';
  const jobs = Object.entries(wf.jobs ?? {});

  /* ---- triggers ---- */
  const triggers = triggersOf(wf);
  const names = Object.keys(typeof triggers === 'string' ? { [triggers]: {} } : Array.isArray(triggers) ? Object.fromEntries(triggers.map((t) => [t, {}])) : triggers);
  const allowed = kind === 'stable' ? ['push', 'workflow_dispatch', 'release'] : ['push', 'workflow_dispatch'];
  for (const name of names) if (!allowed.includes(name)) fail(`trigger "${name}" is not allowed (a fork pull request or an outside event could reach a secret); allowed: ${allowed.join(', ')}`);
  const push = triggers.push ?? {};
  if (JSON.stringify(push.branches) !== JSON.stringify([branch])) fail(`the push trigger must be branches: [${branch}] and nothing else`);
  if ('tags' in push || 'tags-ignore' in push) fail('has a tag trigger: pushing a tag could re-release a version that already exists');
  if (kind === 'stable' && JSON.stringify(triggers.release?.types) !== JSON.stringify(['published'])) fail('the release trigger must be types: [published] (the owner publishing starts the registry listing)');
  for (const [name, job] of jobs) {
    const guard = String(job.if ?? '');
    const onRelease = /github\.event_name\s*==\s*'release'/.test(guard);
    if (!guard.includes(`refs/heads/${branch}`) && !onRelease) fail(`job "${name}" does not check that it runs on refs/heads/${branch} (a manual dispatch could run it on any branch)`);
    if (!/github\.repository\s*==\s*'[^']+\/[^']+'/.test(guard) && name === 'plan') fail('the plan job has no guard that keeps a copy of the repository from releasing');
  }

  /* ---- permissions ---- */
  if (JSON.stringify(wf.permissions) !== JSON.stringify({ contents: 'read' })) fail('does not start with top-level "permissions: contents: read"');
  for (const [name, job] of jobs) {
    const perms = job.permissions;
    if (!perms || typeof perms !== 'object') {
      fail(`job "${name}" has no explicit permissions`);
      continue;
    }
    const steps = stepsOf(job);
    const touchesReleases = steps.some((s) => /tauri-apps\/tauri-action@/.test(s.uses ?? '') || isRun(s, /gh release (upload|create|edit|delete)/));
    const attests = steps.some((s) => /actions\/attest-build-provenance@/.test(s.uses ?? ''));
    const oidc = steps.some((s) => isRun(s, /mcp-publisher login github-oidc/));
    for (const [scope, level] of Object.entries(perms)) {
      if (level !== 'read' && level !== 'write') fail(`job "${name}": permission ${scope}: ${level}`);
      if (level !== 'write') continue;
      if (scope === 'contents' && !touchesReleases) fail(`job "${name}" has contents: write but creates or uploads no release`);
      else if (scope === 'id-token' && !attests && !oidc) fail(`job "${name}" has id-token: write but attests nothing`);
      else if (scope === 'attestations' && !attests) fail(`job "${name}" has attestations: write but attests nothing`);
      else if (!['contents', 'id-token', 'attestations'].includes(scope)) fail(`job "${name}" has ${scope}: write, which no release job needs`);
    }
    if (attests && !(perms['id-token'] === 'write' && perms.attestations === 'write')) fail(`job "${name}" attests files but lacks id-token and attestations write access`);
  }

  /* ---- runners ---- */
  for (const [name, job] of jobs) {
    const runner = job['runs-on'];
    if (runner !== '${{ matrix.os }}' && !STANDARD_RUNNERS.has(runner)) fail(`job "${name}": runner "${runner}" is not a standard runner`);
  }
  for (const m of text.matchAll(/"os"\s*:\s*"([^"]+)"/g)) if (!STANDARD_RUNNERS.has(m[1])) fail(`matrix runner "${m[1]}" is not a standard runner`);
  if (!/tauri\.windows\.conf\.json/.test(text) || !/windows-latest/.test(text) || !/windows-x86_64/.test(text)) fail('does not add the Windows build when tauri.windows.conf.json exists');
  if (!/darwin-aarch64/.test(text)) fail('does not build the Apple silicon Mac');

  /* ---- actions: approved and pinned ---- */
  for (const [name, job] of jobs) {
    for (const step of stepsOf(job)) {
      if (!step.uses) continue;
      const [action, ref] = String(step.uses).split('@');
      if (!APPROVED_ACTIONS.has(action)) fail(`job "${name}": action ${action} is not on the approved list`);
      else if (ref && ref !== APPROVED_ACTIONS.get(action) && !/^[0-9a-f]{40}$/.test(ref)) fail(`job "${name}": ${step.uses} is not the version the repository uses (${action}@${APPROVED_ACTIONS.get(action)})`);
      if (!ref || !/^(v\d+(\.\d+){0,2}|[0-9a-f]{40})$/.test(ref)) fail(`job "${name}": ${step.uses} is not pinned to a version`);
    }
  }

  /* ---- releases: one creator, never published, never reached by the API ---- */
  let creators = 0;
  for (const [name, job] of jobs) {
    const steps = stepsOf(job);
    for (const step of steps) {
      if (/tauri-apps\/tauri-action@/.test(step.uses ?? '')) {
        creators += 1;
        const w = step.with ?? {};
        if (kind === 'stable') {
          if (w.releaseDraft !== true) fail(`job "${name}": the stable release is not created as a draft (releaseDraft must be the boolean true)`);
          if (w.prerelease !== false) fail(`job "${name}": a stable release must not be marked as a prerelease`);
        } else {
          if (w.prerelease !== true) fail(`job "${name}": a dev build is not a prerelease, so Stable users could see it as the latest release`);
          if (w.releaseDraft !== true) fail(`job "${name}": a dev build is created public (releaseDraft must be the boolean true): its files would be downloadable before the signing check has run`);
        }
        if (w.includeUpdaterJson !== true) fail(`job "${name}": tauri-action does not produce latest.json (includeUpdaterJson)`);
        // The Tauri CLI skips the disk image's Finder styling (background, window size, icon places) when CI=true, which
        // GitHub always sets, unless TAURI_BUNDLER_DMG_IGNORE_CI is "true": without it every release disk image is unstyled.
        if (step.env?.TAURI_BUNDLER_DMG_IGNORE_CI !== 'true') fail(`job "${name}": the build step does not set TAURI_BUNDLER_DMG_IGNORE_CI to "true", so the disk image would have no install window on a runner`);
        if (String(w.tagName ?? '') === '') fail(`job "${name}": tauri-action has no tagName`);
      }
      const run = code(step.run);
      if (/gh\s+api\b/.test(run) || /(curl|wget)\b[^\n]*(api\.github\.com|\/releases)/.test(run)) fail(`job "${name}": reaches GitHub releases through the API, which can publish or rewrite them`);
      // The only release changes a workflow may make: the dev workflow making its own checked draft public as a
      // prerelease; deleting a draft that failed (stable and dev); and deleting older dev drafts. Everything else is refused,
      // and every delete must look at the release first and only touch a draft.
      const publishDev = 'gh release edit "v$DEV_VERSION" --draft=false --prerelease --latest=false';
      const deleteDev = 'gh release delete "v$DEV_VERSION" --yes';
      const deleteStable = 'gh release delete "$TAG" --yes';
      const deleteOld = 'gh release delete "$tag" --yes';
      const allowedDelete = kind === 'dev' ? [deleteDev, deleteOld] : [deleteStable];
      let rest = run;
      if (kind === 'dev') rest = rest.split(publishDev).join('');
      for (const form of allowedDelete) rest = rest.split(form).join('');
      const looksFirst = /gh release view[^\n]*isDraft/.test(run) && /=\s*"true"/.test(run);
      if (run.includes(deleteDev) || run.includes(deleteStable)) {
        if (!looksFirst) fail(`job "${name}": deletes a release without first checking that it is a draft`);
        if (!/always\(\)/.test(String(job.if ?? ''))) fail(`job "${name}": the job that deletes a failed draft does not run after a failure (if: always() is missing)`);
        // Right after the delete (before any "else"), the summary says what was deleted and why.
        const form = run.includes(deleteDev) ? deleteDev : deleteStable;
        const afterDelete = run.slice(run.indexOf(form)).split(/\n\s*else\b/)[0];
        if (!/GITHUB_STEP_SUMMARY/.test(afterDelete)) fail(`job "${name}": the job that deletes a failed draft does not say in its summary what was deleted and why`);
      }
      if (run.includes(deleteOld)) {
        // Older dev drafts: only drafts, only dev version names, never the current build, each looked at again first.
        const where = `job "${name}", step "${step.name}"`;
        if (kind !== 'dev') fail(`${where}: deletes releases by name in the stable workflow`);
        if (!/vars\.DEV_CHANNEL_PUBLISH\s*!=\s*'true'/.test(String(step.if ?? ''))) fail(`${where}: the cleanup of older dev drafts can run while Dev builds are published (it needs "if: vars.DEV_CHANNEL_PUBLISH != 'true'")`);
        if (!/select\(\.isDraft == true and /.test(run)) fail(`${where}: the list of releases to delete is not limited to drafts (select(.isDraft == true ...))`);
        if (!run.includes('test("^v[0-9]+\\\\.[0-9]+\\\\.[0-9]+-dev\\\\.[0-9]+$")')) fail(`${where}: the list of releases to delete is not limited to dev version names (^vX.Y.Z-dev.N$)`);
        if (!/\.tagName != \$cur/.test(run)) fail(`${where}: the build that was just made is not excluded from the cleanup`);
        const view = run.search(/state=\$\(gh release view "\$tag"[^\n]*--json isDraft/);
        const test = run.search(/if \[ "\$state" = "true" \]/);
        const del = run.indexOf(deleteOld);
        if (view < 0 || test < 0 || !(view < test && test < del)) fail(`${where}: each release is not looked at again, and found to be a draft, just before it is deleted`);
      }
      // Dev builds are published only with the owner's variable, which is off by default.
      if (kind === 'dev' && (run.includes(publishDev) || /gh release upload dev-channel/.test(run) || /gh release create dev-channel/.test(run))) {
        if (!/vars\.DEV_CHANNEL_PUBLISH\s*==\s*'true'/.test(String(step.if ?? ''))) fail(`job "${name}", step "${step.name}": publishes a dev build or moves the dev channel without "if: vars.DEV_CHANNEL_PUBLISH == 'true'" (nothing is published without the owner)`);
      }
      if (/--draft\s*(=|\s)\s*false/.test(rest) || /--latest\b/.test(rest) || /gh\s+release\s+(edit|delete)\b/.test(rest)) fail(`job "${name}": edits, publishes or deletes a release other than as allowed (only the owner publishes a stable release)`);
      if (run.includes(publishDev)) {
        const at = steps.indexOf(step);
        const before = (re) => steps.slice(0, at).some((x) => isRun(x, re) || re.test(String(x.uses ?? '')));
        if (!before(/verify-update-manifest\.mjs/) || !before(/actions\/attest-build-provenance@/) || !before(/gh release view[^\n]*isDraft/)) fail(`job "${name}": makes the dev build public before the manifest check, the attestation and a draft check`);
        // The dev-channel release must be known to be a prerelease before anything is made public: if that check failed
        // afterwards, a public prerelease that nothing points to would be left behind.
        if (!before(/gh release view dev-channel[^\n]*isPrerelease/)) fail(`job "${name}": makes the dev build public before checking that the dev-channel release is a prerelease`);
      }
      if (run.includes(deleteDev) && !(/gh release view[^\n]*isDraft/.test(run) && /=\s*"true"/.test(run))) fail(`job "${name}": deletes a release without first checking that it is a draft`);
      for (const m of run.matchAll(/gh\s+release\s+create\b[^\n]*/g)) {
        if (kind === 'stable' || !/dev-channel/.test(m[0]) || !/--prerelease/.test(m[0])) fail(`job "${name}": creates a release other than the dev-channel pointer`);
      }
      if (/(softprops\/action-gh-release|ncipollo\/release-action|actions\/create-release|marvinpinto|release-drafter)/.test(String(step.uses ?? ''))) fail(`job "${name}": another action creates releases`);
    }
  }
  if (creators !== 1) fail(`exactly one step may create the release (tauri-action); found ${creators}`);

  // Look at the release before uploading into it.
  for (const [name, job] of jobs) {
    const steps = stepsOf(job);
    const upload = steps.findIndex((s) => /tauri-apps\/tauri-action@/.test(s.uses ?? '') || isRun(s, /gh release upload/));
    if (upload < 0) continue;
    const check = steps.findIndex((s) => isRun(s, /gh release view[^\n]*isDraft/));
    if (check < 0 || check > upload) fail(`job "${name}" uploads into a release without first checking it is not already published`);
  }
  if (kind === 'stable') {
    const finish = jobs.find(([, j]) => stepsOf(j).some((s) => isRun(s, /gh release upload/)));
    if (!finish) fail('no job adds the checksums and extras to the draft');
    else {
      const steps = stepsOf(finish[1]);
      const last = steps.at(-1);
      if (!isRun(last, /isDraft/)) fail('the last step of the finishing job does not confirm the release is still a draft');
    }
  }

  /* ---- two keys and where they live ---- */
  const keyName = kind === 'stable' ? 'TAURI_SIGNING_PRIVATE_KEY' : 'TAURI_DEV_SIGNING_PRIVATE_KEY';
  const otherKey = kind === 'stable' ? 'TAURI_DEV_SIGNING_PRIVATE_KEY' : 'TAURI_SIGNING_PRIVATE_KEY';
  const env = kind === 'stable' ? 'release' : 'dev-release';
  const allSecrets = secretsIn(wf.jobs);
  if (allSecrets.some((s) => s === otherKey || s === `${otherKey}_PASSWORD`)) fail(`uses the ${kind === 'stable' ? 'Dev' : 'Stable'} update key (${otherKey}); each workflow has only its own`);
  for (const [name, job] of jobs) {
    const steps = stepsOf(job);
    const builds = steps.some((s) => /tauri-apps\/tauri-action@/.test(s.uses ?? ''));
    if (builds) {
      const envOf = typeof job.environment === 'string' ? job.environment : job.environment?.name;
      if (envOf !== env) fail(`job "${name}" builds with the ${kind} update key but does not run in the "${env}" Environment (where only the right branch, and for Stable the owner's approval, unlocks it)`);
      const step = steps.find((s) => /tauri-apps\/tauri-action@/.test(s.uses ?? ''));
      const value = String(step.env?.TAURI_SIGNING_PRIVATE_KEY ?? '');
      if (!new RegExp(`^\\$\\{\\{\\s*secrets\\.${keyName}\\s*\\}\\}$`).test(value)) fail(`job "${name}": the build signs with ${value || 'nothing'}, not secrets.${keyName}`);
    } else if (job.environment) {
      fail(`job "${name}" runs in an Environment but builds nothing`);
    }
  }
  const verifyStep = jobs.flatMap(([, j]) => stepsOf(j)).find((s) => isRun(s, /verify-update-manifest\.mjs/));
  if (!verifyStep) fail('does not check latest.json (scripts/verify-update-manifest.mjs)');
  else if (!new RegExp(`--key ${kind}\\b`).test(verifyStep.run)) fail(`the manifest check does not require the ${kind} key (--key ${kind})`);
  else if (!/--bundle/.test(verifyStep.run)) fail('the manifest check does not open the Mac archive (--bundle)');

  /* ---- secrets reach only the steps that need them ---- */
  if (secretsIn(wf.env).length) fail('a secret is set at workflow level, so every step of every job sees it');
  for (const [name, job] of jobs) {
    if (secretsIn(job.env).length) fail(`job "${name}" sets a secret at job level, so every step (pnpm install, third-party actions) sees it`);
    for (const step of stepsOf(job)) {
      const label = step.name ?? step.uses ?? '';
      const key = `${step.uses ?? ''} ${step.name ?? ''}`;
      if (secretsIn(step.run).length || secretsIn(step.with).length || secretsIn(step.if).length) fail(`job "${name}", step "${label}": a secret is written into the script, an input or a condition instead of the step's env`);
      if (secretsIn(step.env).length && !SECRET_STEPS.some((re) => re.test(step.uses ?? '') || re.test(step.name ?? ''))) fail(`job "${name}", step "${label}": a secret reaches a step that does not need it (${key.trim()})`);
    }
  }

  /* ---- signing: whose certificate signs what ---- */
  const secretNames = [...new Set(secretsIn(wf.jobs))];
  if (kind === 'dev') {
    const reused = secretNames.filter((n) => /^(APPLE_|SELFSIGNED_)/.test(n));
    if (reused.length) fail(`dev builds use the release signing identity (${reused.join(', ')}); code on dev could then sign an app macOS treats as FlowShip. Dev builds have their own certificate (DEVCHANNEL_*)`);
  } else {
    const dev = secretNames.filter((n) => /^DEVCHANNEL_/.test(n));
    if (dev.length) fail(`releases use the dev signing certificate (${dev.join(', ')})`);
  }

  /* ---- signing ---- */
  for (const [name, job] of jobs) {
    const steps = stepsOf(job);
    const i = steps.findIndex((s) => /tauri-apps\/tauri-action@/.test(s.uses ?? ''));
    if (i < 0) continue;
    const identity = String(steps[i].env?.APPLE_SIGNING_IDENTITY ?? '');
    if (!/secrets\./.test(identity) || /'-'|"-"|\|\|\s*-\s*\}\}/.test(identity)) fail(`job "${name}": the Mac identity is missing or falls back to ad hoc signing ("-")`);
    // One complete set: the certificate, its password and the identity are chosen together, never one from each set.
    for (const v of ['APPLE_CERTIFICATE', 'APPLE_CERTIFICATE_PASSWORD', 'APPLE_SIGNING_IDENTITY']) {
      if (!/secrets\./.test(String(steps[i].env?.[v] ?? ''))) fail(`job "${name}": ${v} is not set from a secret`);
    }
    if (kind === 'stable') {
      const set = ['APPLE_CERTIFICATE', 'APPLE_CERTIFICATE_PASSWORD', 'APPLE_SIGNING_IDENTITY'].map((v) => String(steps[i].env?.[v] ?? ''));
      const guarded = set.every((v) => /secrets\.APPLE_CERTIFICATE != ''/.test(v) && /secrets\.APPLE_CERTIFICATE_PASSWORD != ''/.test(v) && /secrets\.APPLE_SIGNING_IDENTITY != ''/.test(v));
      if (!guarded) fail(`job "${name}": the certificate, password and identity are not chosen together (a Developer ID certificate could be paired with the self-signed identity)`);
    }
    // The notarization key file is written into the workspace: it must be removed again whatever happens.
    const writesKey = steps.some((s) => isRun(s, /AuthKey\.p8/));
    if (writesKey && !steps.slice(i + 1).some((s) => /always\(\)/.test(String(s.if ?? '')) && isRun(s, /rm\s+-rf\s+\.signing/))) fail(`job "${name}": writes the App Store Connect key into the workspace and never removes it (add a step with if: always())`);
    if (!steps.slice(i + 1).some((s) => isRun(s, /check-signing\.sh --app/))) fail(`job "${name}": the built app's signature is not checked with scripts/check-signing.sh --app`);
    else if (!steps.slice(i + 1).some((s) => isRun(s, new RegExp(`check-signing\\.sh --app \\S+ --channel ${kind}\\b`)))) fail(`job "${name}": the signature check does not name its channel (--channel ${kind}): dev builds are checked against the dev certificate, releases against the release identity`);
    if (!steps.some((s) => /^Stop early/.test(s.name ?? '') && isRun(s, /No signing identity/) && isRun(s, /missing/i))) fail(`job "${name}": does not stop when there is no complete signing identity (saying which secrets are missing), so an ad hoc build could ship`);
    if (!steps.some((s) => /^Stop early/.test(s.name ?? '') && isRun(s, new RegExp(keyName)))) fail(`job "${name}": does not stop early when the update key is missing`);
  }

  /* ---- the Windows installer is part of the manifest ---- */
  // The entries the app reads (scripts/verify-update-manifest.mjs reads them from the app's source): the Mac archive under
  // darwin-aarch64-app and darwin-aarch64, the Windows installer under windows-x86_64-nsis and windows-x86_64.
  if (!/platforms=darwin-aarch64 darwin-aarch64-app windows-x86_64 windows-x86_64-nsis"/.test(text)) fail('the platforms the manifest must name are not exactly the four entries the app reads (darwin-aarch64, darwin-aarch64-app, windows-x86_64, windows-x86_64-nsis) when the Windows build runs');
  if (!/platforms=darwin-aarch64 darwin-aarch64-app"/.test(text)) fail('without the Windows build the platforms are not darwin-aarch64 and darwin-aarch64-app, the two Mac entries the app reads');
  const manifestStep = jobs.flatMap(([, j]) => stepsOf(j)).find((x) => isRun(x, /verify-update-manifest\.mjs/));
  if (manifestStep) {
    // The comment lines are dropped first: a check that only a comment mentions is not a check.
    const run = code(manifestStep.run).split('\n').map((l) => l.trim());
    const initial = run.some((l) => l === 'windows=""');
    const caseLine = run.some((l) => l === 'case " $PLATFORMS " in *" windows-x86_64-nsis "*) windows="--windows assets" ;; esac');
    const verifyLine = run.find((l) => l.startsWith('node scripts/verify-update-manifest.mjs '));
    const passes = verifyLine && /\s\$windows(\s|$)/.test(verifyLine) && /\s--bundle\s/.test(verifyLine) && /\s\$PLATFORMS$/.test(verifyLine);
    if (!initial || !caseLine) fail('the manifest check step does not set --windows assets when the platforms include windows-x86_64-nsis (the case line is missing, commented out or broken)');
    if (!passes) fail('the manifest check line does not pass the --windows setting ($windows) with --bundle and the platforms to scripts/verify-update-manifest.mjs');
    if (/--windows[ \t]*(\n|$)|--windows[ \t]+--/.test(code(manifestStep.run))) fail('the manifest check has a --windows with no folder after it');
  }

  /* ---- the files are looked at before anything is added to the draft ---- */
  for (const [name, job] of jobs) {
    const steps = stepsOf(job);
    const check = steps.findIndex((x) => isRun(x, /node scripts\/verify-update-manifest\.mjs /));
    const upload = steps.findIndex((x) => isRun(x, /gh release upload/));
    if (check >= 0 && upload >= 0 && upload < check) fail(`job "${name}": adds files to the release before the update files are checked, so a failed check would leave them behind`);
  }

  /* ---- Developer ID builds must be notarized ---- */
  if (kind === 'stable') {
    const buildJob = jobs.find(([, j]) => stepsOf(j).some((x) => /tauri-apps\/tauri-action@/.test(x.uses ?? '')));
    const bsteps = buildJob ? stepsOf(buildJob[1]) : [];
    const stop = bsteps.find((x) => /^Stop early/.test(x.name ?? ''));
    const build = bsteps.findIndex((x) => /tauri-apps\/tauri-action@/.test(x.uses ?? ''));
    if (!stop || !stop.id) fail('the stop-early check has no id, so a later step cannot tell whether Developer ID signing was used');
    else {
      for (const key of ['APPLE_API_ISSUER', 'APPLE_API_KEY', 'APPLE_API_KEY_P8']) {
        if (!new RegExp(`api="\\$api ${key}"`).test(stop.run ?? '')) fail(`the stop-early check does not require ${key} when the Developer ID set is used (a build signed but not notarized is blocked by Gatekeeper)`);
      }
      if (!/developer_id=true/.test(stop.run ?? '')) fail('the stop-early check does not record that Developer ID signing is in use');
      const staple = bsteps.findIndex((x) => isRun(x, /xcrun stapler validate/));
      if (staple < 0 || staple < build) fail('nothing confirms the stapled notarization ticket on the built app after the build (xcrun stapler validate)');
      else if (!new RegExp(`steps\\.${stop.id}\\.outputs\\.developer_id\\s*==\\s*'true'`).test(String(bsteps[staple].if ?? ''))) fail('the stapler check does not run exactly when Developer ID signing was used');
    }
  }

  /* ---- a stable draft that did not pass is deleted, not kept ---- */
  if (kind === 'stable') {
    const gone = jobs.find(([, j]) => stepsOf(j).some((x) => isRun(x, /gh release delete "\$TAG" --yes/)));
    if (!gone) fail('the stable workflow keeps the draft of a build that failed a check (a retitled draft can still be published by mistake, and a rerun would not restore its name): it must delete it, as the dev workflow does');
    else if (!/needs\.finish\.result\s*!=\s*'success'/.test(String(gone[1].if ?? '')) || !/always\(\)/.test(String(gone[1].if ?? ''))) fail('the job that deletes a failed stable draft does not run when the finishing job failed');
  }
  if (kind === 'dev') {
    const says = jobs.flatMap(([, j]) => stepsOf(j)).some((x) => /vars\.DEV_CHANNEL_PUBLISH\s*!=\s*'true'/.test(String(x.if ?? '')) && isRun(x, /GITHUB_STEP_SUMMARY/) && isRun(x, /DEV_CHANNEL_PUBLISH/));
    if (!says) fail('with DEV_CHANNEL_PUBLISH unset the job does not say, in its summary, that the dev build stays a draft');
  }

  /* ---- a dev build that did not pass is removed ---- */
  if (kind === 'dev') {
    const discard = jobs.find(([, j]) => stepsOf(j).some((x) => isRun(x, /gh release delete "v\$DEV_VERSION" --yes/)));
    if (!discard) fail('nothing deletes the draft of a dev build that failed a check');
    else if (!/always\(\)/.test(String(discard[1].if ?? ''))) fail('the job that deletes a failed dev build does not run when an earlier job failed (if: always() is missing)');
  }

  /* ---- an attestation of every file, after the manifest was checked ---- */
  const attestJob = jobs.find(([, j]) => stepsOf(j).some((s) => /actions\/attest-build-provenance@/.test(s.uses ?? '')));
  if (!attestJob) fail('does not attest the build files (actions/attest-build-provenance)');
  else {
    const steps = stepsOf(attestJob[1]);
    const a = steps.findIndex((s) => /actions\/attest-build-provenance@/.test(s.uses ?? ''));
    const v = steps.findIndex((s) => isRun(s, /verify-update-manifest\.mjs/));
    if (v < 0 || v > a) fail('attests the files before checking the update manifest');
    if (steps[a].with?.['subject-path'] !== 'assets/*') fail('the attestation does not cover every file in assets/');
  }

  if (kind === 'dev') {
    const pointer = jobs.flatMap(([, j]) => stepsOf(j)).findIndex((s) => isRun(s, /gh release upload dev-channel/));
    const verify = jobs.flatMap(([, j]) => stepsOf(j)).findIndex((s) => isRun(s, /verify-update-manifest\.mjs/));
    if (pointer < 0) fail('never moves the dev-channel release');
    if (pointer >= 0 && verify >= 0 && pointer < verify) fail('moves the dev channel before the update files are checked');
  }
  return out;
}

/** brand.json and tauri.conf.json agree with what the workflows publish. */
export function configProblems(brand, tauriConf) {
  const out = [];
  const stable = brand.channels?.stable?.manifest ?? '';
  const dev = brand.channels?.dev?.manifest ?? '';
  const repoUrl = `https://github.com/${brand.repo}`;
  if (stable !== `${repoUrl}/releases/latest/download/latest.json`) out.push('the stable manifest is not releases/latest/download/latest.json, which skips drafts and prereleases');
  if (dev !== `${repoUrl}/releases/download/dev-channel/latest.json`) out.push('the dev manifest is not the dev-channel release');
  if (!(tauriConf.plugins?.updater?.endpoints ?? []).includes(stable)) out.push('tauri.conf.json does not list the stable manifest as an updater endpoint');
  if (tauriConf.bundle?.createUpdaterArtifacts !== true) out.push('tauri.conf.json does not create updater artifacts');
  const pubkey = tauriConf.plugins?.updater?.pubkey;
  if (!pubkey) out.push('tauri.conf.json has no updater public key (the Stable key)');
  if (pubkey && brand.channels?.dev?.pubkey && brand.channels.dev.pubkey === pubkey) out.push('the Dev key in brand.json is the Stable key: the two keys must be different, or a dev build could pass as a release');
  return out;
}

/** Moves the step that starts with `startMarker` (up to `endMarker`) to the end of the file's last job, for a self-test. */
function moveBlock(text, startMarker, endMarker) {
  const a = text.indexOf(startMarker);
  const b = text.indexOf(endMarker, a);
  if (a < 0 || b < 0) throw new Error('self-test: the step to move was not found, the rule it guards cannot be tested');
  const block = text.slice(a, b);
  const rest = text.slice(0, a) + text.slice(b);
  // Put it right after the step that publishes the build.
  const publish = rest.indexOf('      - name: Make this build public as a prerelease');
  const next = rest.indexOf('      - name:', publish + 10);
  return rest.slice(0, next) + block + rest.slice(next);
}

/** Moves the block from `start` up to `end` so that it sits right before `before`, for a self-test. */
function moveBefore(text, start, end, before) {
  const a = text.indexOf(start);
  const b = text.indexOf(end, a);
  if (a < 0 || b < 0 || text.indexOf(before) < 0) throw new Error('self-test: the step to move was not found, the rule it guards cannot be tested');
  const block = text.slice(a, b);
  const rest = text.slice(0, a) + text.slice(b);
  const at = rest.indexOf(before);
  return rest.slice(0, at) + block + rest.slice(at);
}

function mutate(text, from, to) {
  if (!from.test(text)) throw new Error(`self-test: ${from} not found, the rule it guards cannot be tested`);
  return text.replace(from, to);
}

/** The Windows installer check itself (scripts/verify-update-manifest.mjs --windows) notices what it is for. */
function windowsInstallerSelfTest() {
  const broken = [];
  const made = [];
  const folder = () => {
    const d = mkdtempSync(join(tmpdir(), 'flowship-win-'));
    made.push(d);
    return d;
  };
  try {
    const dir = folder();
    writeFileSync(join(dir, 'FlowShip_0.1.3_x64-setup.exe'), 'installer');
    writeFileSync(join(dir, 'FlowShip_0.1.3_x64-setup.exe.sig'), 'SIGNATURE\n');
    const url = 'https://github.com/o/r/releases/download/v0.1.3/FlowShip_0.1.3_x64-setup.exe';
    const entry = { url, signature: 'SIGNATURE' };
    const good = { platforms: { 'windows-x86_64-nsis': entry, 'windows-x86_64': entry } };
    // The signature itself is checked against the bytes by scripts/verify-update-manifest.test.mjs, with key pairs made there.
    const opts = { repo: 'o/r', product: 'FlowShip' };
    const expect = (name, manifest, version, where = dir) => {
      if (problemsWithWindows(manifest, where, version, opts).length === 0) broken.push(`self-test: the Windows installer check did not notice: ${name}`);
    };
    if (problemsWithWindows(good, dir, '0.1.3', opts).length) broken.push('self-test: the Windows installer check refuses a correct set of files');
    expect('no windows-x86_64-nsis entry', { platforms: { 'windows-x86_64': entry } }, '0.1.3');
    expect('an entry that names another file', { platforms: { ...good.platforms, 'windows-x86_64-nsis': { ...entry, url: url.replace('x64-setup', 'other') } } }, '0.1.3');
    expect('an entry at another address', { platforms: { ...good.platforms, 'windows-x86_64-nsis': { ...entry, url: url.replace('github.com/o/r', 'github.com/x/y') } } }, '0.1.3');
    expect('an entry with another signature', { platforms: { ...good.platforms, 'windows-x86_64-nsis': { ...entry, signature: 'OTHER' } } }, '0.1.3');
    expect('an installer for another version', good, '0.1.4');
    expect('no installer at all', good, '0.1.3', folder());
  } finally {
    for (const d of made) rmSync(d, { recursive: true, force: true });
  }
  return broken;
}

/** Each rule must notice a file that breaks it. */
function selfTest(stable, dev) {
  const broken = windowsInstallerSelfTest();
  const expect = (name, kind, text, needle) => {
    const found = problems(text, kind).some((p) => p.includes(needle));
    if (!found) broken.push(`self-test: the check for "${name}" did not notice a file that breaks it (looking for "${needle}")`);
  };
  const addStep = (text, step) => text.replace(/(\n    steps:\n)/, `$1${step}`);

  // Triggers and refs.
  expect('a pull_request trigger', 'stable', mutate(stable, /\non:\n/, '\non:\n  pull_request:\n'), 'not allowed');
  expect('a workflow_run trigger', 'dev', mutate(dev, /\non:\n/, '\non:\n  workflow_run:\n    workflows: [CI]\n'), 'not allowed');
  expect('a tag trigger', 'stable', mutate(stable, /branches: \[master\]/, 'branches: [master]\n    tags: ["v*"]'), 'tag trigger');
  expect('a wider branch list', 'dev', mutate(dev, /branches: \[dev\]/, 'branches: [dev, "**"]'), 'push trigger');
  expect('a job without the ref guard', 'stable', mutate(stable, /    if: needs\.plan\.outputs\.release == 'true' && github\.ref == 'refs\/heads\/master'/, "    if: needs.plan.outputs.release == 'true'"), 'refs/heads/master');
  // Permissions.
  expect('permissions not read-only', 'dev', mutate(dev, /^permissions:\n  contents: read/m, 'permissions:\n  contents: write'), 'permissions');
  expect('contents: write on the plan job', 'stable', mutate(stable, /(  plan:[\s\S]*?permissions:\n      contents: )read/, '$1write'), 'creates or uploads no release');
  expect('a job without permissions', 'dev', mutate(dev, /    timeout-minutes: 10\n    permissions:\n      contents: read\n/, '    timeout-minutes: 10\n'), 'no explicit permissions');
  expect('an extra write permission', 'dev', mutate(dev, /      id-token: write\n      attestations: write\n/, '      id-token: write\n      attestations: write\n      packages: write\n'), 'packages: write');
  // Releases.
  expect('publishing the draft', 'stable', mutate(stable, /releaseDraft: true/, 'releaseDraft: false'), 'draft');
  expect('a string instead of a boolean', 'stable', mutate(stable, /releaseDraft: true/, 'releaseDraft: "false"'), 'draft');
  expect('a second tauri-action step', 'stable', addStep(stable, '      - uses: tauri-apps/tauri-action@v1\n        with:\n          releaseDraft: "false"\n          tagName: v1\n'), 'exactly one step');
  expect('gh release edit', 'stable', addStep(stable, '      - run: gh release edit "$TAG" --draft=false\n'), 'edits, publishes');
  expect('publishing through the API', 'stable', addStep(stable, '      - run: gh api -X PATCH repos/$GITHUB_REPOSITORY/releases/1 -f draft=false\n'), 'through the API');
  expect('curl to the releases API', 'dev', addStep(dev, '      - run: curl -X PATCH https://api.github.com/repos/o/r/releases/1\n'), 'through the API');
  expect('another release action', 'stable', addStep(stable, '      - uses: softprops/action-gh-release@v2\n'), 'approved list');
  expect('uploading without looking first', 'stable', mutate(stable, /gh release view "v\$VERSION" --repo "\$GITHUB_REPOSITORY" --json isDraft --jq \.isDraft/, 'gh release view "v$VERSION" --repo "$GITHUB_REPOSITORY" --json id --jq .id'), 'without first checking');
  expect('a dev build that is not a prerelease', 'dev', mutate(dev, /prerelease: true/, 'prerelease: false'), 'prerelease');
  // Two keys.
  expect('the stable key in the dev workflow', 'dev', mutate(dev, /secrets\.TAURI_DEV_SIGNING_PRIVATE_KEY \}\}\n          TAURI_SIGNING_PRIVATE_KEY_PASSWORD/, 'secrets.TAURI_SIGNING_PRIVATE_KEY }}\n          TAURI_SIGNING_PRIVATE_KEY_PASSWORD'), 'update key');
  expect('the dev key in the stable workflow', 'stable', mutate(stable, /secrets\.TAURI_SIGNING_PRIVATE_KEY \}\}\n          TAURI_SIGNING_PRIVATE_KEY_PASSWORD/, 'secrets.TAURI_DEV_SIGNING_PRIVATE_KEY }}\n          TAURI_SIGNING_PRIVATE_KEY_PASSWORD'), 'update key');
  expect('no protected Environment', 'stable', mutate(stable, /    environment: release\n/, ''), 'Environment');
  expect('the wrong Environment', 'dev', mutate(dev, /environment: dev-release/, 'environment: release'), 'Environment');
  expect('a manifest check with the wrong key', 'dev', mutate(dev, /--key dev/, '--key stable'), '--key dev');
  expect('a manifest check that skips the archive', 'stable', mutate(stable, / --bundle "\$archive"/, ''), '--bundle');
  expect('no manifest check', 'dev', mutate(dev, /node scripts\/verify-update-manifest\.mjs/, 'echo skipped'), 'verify-update-manifest');
  // Secrets.
  expect('a secret at job level', 'stable', mutate(stable, /    environment: release\n/, '    environment: release\n    env:\n      KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}\n'), 'job level');
  expect('a secret at workflow level', 'dev', mutate(dev, /\npermissions:\n  contents: read\n/, '\nenv:\n  K: ${{ secrets.APPLE_CERTIFICATE }}\npermissions:\n  contents: read\n'), 'workflow level');
  expect('a secret in a script', 'dev', addStep(dev, '      - run: echo "${{ secrets.APPLE_CERTIFICATE }}"\n'), 'written into the script');
  expect('a secret for pnpm install', 'stable', mutate(stable, /      - run: pnpm install --frozen-lockfile\n      - run: rustup/, '      - run: pnpm install --frozen-lockfile\n        env:\n          K: ${{ secrets.APPLE_CERTIFICATE }}\n      - run: rustup'), 'does not need it');
  // Signing.
  expect('ad hoc signing', 'dev', mutate(dev, /APPLE_SIGNING_IDENTITY: \$\{\{ secrets\.DEVCHANNEL_IDENTITY \}\}/, "APPLE_SIGNING_IDENTITY: ${{ secrets.DEVCHANNEL_IDENTITY || '-' }}"), 'ad hoc');
  expect('no signature check on the built app', 'stable', mutate(stable, /check-signing\.sh --app/, 'echo'), 'check-signing');
  expect('a mixed set of signing secrets', 'stable', mutate(stable, /APPLE_SIGNING_IDENTITY: \$\{\{ \(secrets\.APPLE_CERTIFICATE != '' && secrets\.APPLE_CERTIFICATE_PASSWORD != '' && secrets\.APPLE_SIGNING_IDENTITY != ''\) && secrets\.APPLE_SIGNING_IDENTITY \|\| secrets\.SELFSIGNED_IDENTITY \}\}/, 'APPLE_SIGNING_IDENTITY: ${{ secrets.APPLE_SIGNING_IDENTITY || secrets.SELFSIGNED_IDENTITY }}'), 'chosen together');
  expect('the release certificate in the dev workflow', 'dev', mutate(dev, /secrets\.DEVCHANNEL_CERTIFICATE \}\}\n          APPLE_CERTIFICATE_PASSWORD/, 'secrets.SELFSIGNED_CERTIFICATE }}\n          APPLE_CERTIFICATE_PASSWORD'), 'release signing identity');
  expect('the dev certificate in the release workflow', 'stable', mutate(stable, /secrets\.SELFSIGNED_IDENTITY \}\}\n          APPLE_API_ISSUER/, 'secrets.DEVCHANNEL_IDENTITY }}\n          APPLE_API_ISSUER'), 'dev signing certificate');
  expect('the App Store Connect key left behind', 'stable', mutate(stable, /      - name: Remove the App Store Connect key from the workspace\n        if: always\(\) && runner\.os == 'macOS'\n        run: rm -rf \.signing\n/, ''), 'never removes it');
  expect('a stop check that does not say what is missing', 'stable', mutate(stable, /Developer ID set is missing:/, 'Developer ID set is not complete:').replace(/missing/gi, 'lacking'), 'which secrets are missing');
  // The Windows installer in the manifest.
  expect('no nsis entry in the platforms', 'stable', mutate(stable, /echo "platforms=darwin-aarch64 darwin-aarch64-app windows-x86_64 windows-x86_64-nsis"/, 'echo "platforms=darwin-aarch64 darwin-aarch64-app windows-x86_64"'), 'windows-x86_64-nsis');
  expect('no darwin-aarch64-app entry in the platforms', 'stable', mutate(stable, /echo "platforms=darwin-aarch64 darwin-aarch64-app windows-x86_64 windows-x86_64-nsis"/, 'echo "platforms=darwin-aarch64 windows-x86_64 windows-x86_64-nsis"'), 'darwin-aarch64-app');
  expect('no darwin-aarch64-app entry in the Mac only platforms', 'dev', mutate(dev, /echo "platforms=darwin-aarch64 darwin-aarch64-app"/, 'echo "platforms=darwin-aarch64"'), 'two Mac entries');
  expect('no nsis entry in the dev platforms', 'dev', mutate(dev, /echo "platforms=darwin-aarch64 darwin-aarch64-app windows-x86_64 windows-x86_64-nsis"/, 'echo "platforms=darwin-aarch64 darwin-aarch64-app windows-x86_64"'), 'windows-x86_64-nsis');
  expect('the Windows installer files not checked', 'stable', mutate(stable, / \$windows \$PLATFORMS/, ' $PLATFORMS'), 'does not pass the --windows setting');
  expect('the Windows installer files not checked in dev', 'dev', mutate(dev, /windows="--windows assets"/, 'windows=""'), 'case line is missing, commented out or broken');
  // The disk image's Finder styling on a runner.
  expect('the disk image styling variable lost (stable)', 'stable', mutate(stable, /          TAURI_BUNDLER_DMG_IGNORE_CI: "true"\n/, ''), 'TAURI_BUNDLER_DMG_IGNORE_CI');
  expect('the disk image styling variable lost (dev)', 'dev', mutate(dev, /          TAURI_BUNDLER_DMG_IGNORE_CI: "true"\n/, ''), 'TAURI_BUNDLER_DMG_IGNORE_CI');
  expect('the disk image styling variable set to false', 'dev', mutate(dev, /TAURI_BUNDLER_DMG_IGNORE_CI: "true"/, 'TAURI_BUNDLER_DMG_IGNORE_CI: "false"'), 'TAURI_BUNDLER_DMG_IGNORE_CI');
  // The Windows installer check cannot be satisfied by a comment or a broken line.
  expect('a commented-out Windows check', 'stable', mutate(stable, /          case " \$PLATFORMS " in/, '          # case " $PLATFORMS " in'), 'case line is missing, commented out or broken');
  expect('a commented-out Windows check in dev', 'dev', mutate(dev, /          case " \$PLATFORMS " in/, '          # case " $PLATFORMS " in'), 'case line is missing, commented out or broken');
  expect('a broken case line', 'stable', mutate(stable, /\*" windows-x86_64-nsis "\*\) windows=/, '*" windows-x86_64 "*) windows='), 'case line is missing, commented out or broken');
  expect('a verify line that does not pass the setting', 'dev', mutate(dev, /--bundle "\$archive" \$windows \$PLATFORMS/, '--bundle "$archive" $PLATFORMS'), 'does not pass the --windows setting');
  expect('a trailing --windows with no folder', 'stable', mutate(stable, /--bundle "\$archive" \$windows \$PLATFORMS/, '--bundle "$archive" $PLATFORMS --windows'), 'no folder after it');
  // The files are checked before anything is added to the draft; a failed draft is marked.
  expect('uploads before the check', 'stable', moveBefore(stable, '      - name: Add the MCP bundle, checksums and stable download names to the draft', '      - name: Attest every file', '      - name: Check the update files before anything is added to the draft'), 'before the update files are checked');
  expect('a failed stable draft that is kept', 'stable', mutate(stable, /gh release delete "\$TAG" --yes/, 'echo "$TAG"'), 'keeps the draft of a build that failed');
  expect('a failed stable draft that is only retitled', 'stable', mutate(stable, /gh release delete "\$TAG" --yes/, 'gh release edit "$TAG" --title "FAILED CHECK, do not publish: $TAG"'), 'keeps the draft of a build that failed');
  expect('a failed stable draft job that does not run after a failure', 'stable', mutate(stable, /    if: always\(\) && github\.ref == 'refs\/heads\/master' && needs\.plan\.result/, "    if: github.ref == 'refs/heads/master' && needs.plan.result"), 'does not run');
  expect('deleting a stable release without looking at the state', 'stable', mutate(stable, /          if \[ "\$state" = "true" \]; then\n            gh release delete "\$TAG"/, '          if true; then\n            gh release delete "$TAG"'), 'without first checking that it is a draft');
  expect('deleting a stable draft without saying why', 'stable', mutate(stable, /\} >> "\$GITHUB_STEP_SUMMARY"\n          else/, '} > /dev/null\n          else'), 'what was deleted and why');
  // Older dev drafts are cleaned up only while nothing publishes, and only drafts with dev version names can be touched.
  expect('the cleanup may run while Dev builds are published', 'dev', mutate(dev, /      - name: Keep the newest dev draft only \(publishing is off\)\n        if: vars\.DEV_CHANNEL_PUBLISH != 'true'\n/, '      - name: Keep the newest dev draft only (publishing is off)\n'), 'can run while Dev builds are published');
  expect('a cleanup that is not limited to drafts', 'dev', mutate(dev, /select\(\.isDraft == true and /, 'select('), 'not limited to drafts');
  expect('a cleanup that is not limited to dev names', 'dev', mutate(dev, / and \(\.tagName \| test\("\^v\[0-9\]\+\\\\\.\[0-9\]\+\\\\\.\[0-9\]\+-dev\\\\\.\[0-9\]\+\$"\)\)/, ''), 'not limited to dev version names');
  expect('a cleanup that can delete the build just made', 'dev', mutate(dev, / and \.tagName != \$cur/, ''), 'not excluded from the cleanup');
  expect('a cleanup that does not look again before deleting', 'dev', mutate(dev, /                if \[ "\$state" = "true" \]; then\n                  gh release delete "\$tag"/, '                if true; then\n                  gh release delete "$tag"'), 'looked at again');
  expect('a cleanup that deletes every release it lists', 'dev', mutate(dev, /gh release list --limit 200 --repo "\$GITHUB_REPOSITORY" --json tagName,isDraft \\\n\s+\| jq -r --arg cur "\$cur" '[^\n]*' \\\n/, 'gh release list --limit 200 --repo "$GITHUB_REPOSITORY" --json tagName --jq \'.[].tagName\' \\\n'), 'not limited to drafts');
  // Dev builds are published only with the owner's variable.
  expect('publishing a dev build without the variable', 'dev', mutate(dev, /      - name: Make this build public as a prerelease \(it passed every check\)\n        if: vars\.DEV_CHANNEL_PUBLISH == 'true'\n/, '      - name: Make this build public as a prerelease (it passed every check)\n'), 'DEV_CHANNEL_PUBLISH');
  expect('moving the dev channel without the variable', 'dev', mutate(dev, /      - name: Point the dev channel at this build \(only now that it is checked\)\n        if: vars\.DEV_CHANNEL_PUBLISH == 'true'\n/, '      - name: Point the dev channel at this build (only now that it is checked)\n'), 'DEV_CHANNEL_PUBLISH');
  expect('the variable tested for the wrong value', 'dev', mutate(dev, /      - name: Make this build public as a prerelease \(it passed every check\)\n        if: vars\.DEV_CHANNEL_PUBLISH == 'true'/, "      - name: Make this build public as a prerelease (it passed every check)\n        if: vars.DEV_CHANNEL_PUBLISH != 'true'"), 'DEV_CHANNEL_PUBLISH');
  expect('no word about a draft that stays a draft', 'dev', mutate(dev, /      - name: Say what happens to this build \(publishing is off\)\n        if: vars\.DEV_CHANNEL_PUBLISH != 'true'\n/, '      - name: Say what happens to this build (publishing is off)\n        if: vars.DEV_CHANNEL_PUBLISH == \'true\'\n'), 'stays a draft');
  // Notarization and the stapled ticket.
  expect('notarization not required', 'stable', mutate(stable, /              \[ "\$HAS_APPLE_API_KEY_P8" = "true" \] \|\| api="\$api APPLE_API_KEY_P8"\n/, ''), 'APPLE_API_KEY_P8');
  expect('no stapler check', 'stable', mutate(stable, /xcrun stapler validate/, 'echo'), 'stapled');
  expect('a stapler check that always runs or never runs', 'stable', mutate(stable, /steps\.identity\.outputs\.developer_id == 'true'/, 'true'), 'exactly when');
  expect('a stop-early check without an id', 'stable', mutate(stable, /        id: identity\n/, ''), 'no id');
  // A dev build is held until it passed.
  expect('a dev build created public', 'dev', mutate(dev, /releaseDraft: true/, 'releaseDraft: false'), 'downloadable');
  expect('publishing a dev build before the checks', 'dev', mutate(dev, /node scripts\/verify-update-manifest\.mjs/, 'echo skipped'), 'before the manifest check');
  expect('publishing a dev build as latest', 'dev', mutate(dev, / --prerelease --latest=false/, ' --latest'), 'other than as allowed');
  expect('a failed dev build left behind', 'dev', mutate(dev, /gh release delete "v\$DEV_VERSION" --yes/, 'echo kept'), 'failed a check');
  expect('a discard job that does not run after a failure', 'dev', mutate(dev, /if: always\(\) && github\.ref == 'refs\/heads\/dev'/, "if: github.ref == 'refs/heads/dev'"), 'always()');
  expect('checking the dev-channel release only after publishing', 'dev', moveBlock(dev, '      - name: Stop if the dev-channel release is a normal published release', '      - name: Make this build public as a prerelease'), 'dev-channel release is a prerelease');
  // The signing check names its channel; actions are the versions the repository uses.
  expect('a signing check without a channel', 'dev', mutate(dev, / --channel dev/, ''), 'name its channel');
  expect('the wrong channel', 'stable', mutate(stable, / --channel stable/, ' --channel dev'), 'name its channel');
  expect('an old action version', 'stable', mutate(stable, /actions\/checkout@v7/, 'actions/checkout@v4'), 'the version the repository uses');
  // Attestation, runners, pins.
  expect('a missing attestation', 'dev', mutate(dev, /actions\/attest-build-provenance@v\d+/, 'actions/checkout@v4'), 'attest');
  expect('an attestation of fewer files', 'stable', mutate(stable, /subject-path: assets\/\*/, 'subject-path: assets/*.dmg'), 'every file');
  expect('a larger runner', 'stable', mutate(stable, /runs-on: ubuntu-latest/, 'runs-on: ubuntu-latest-8-cores'), 'standard runner');
  expect('an unpinned action', 'dev', mutate(dev, /pnpm\/action-setup@v6/, 'pnpm/action-setup@main'), 'pinned');
  expect('no Windows build', 'dev', mutate(dev, /tauri\.windows\.conf\.json/g, 'tauri.nothing.json'), 'Windows');
  expect('the dev pointer moving without a check', 'dev', mutate(dev, /node scripts\/verify-update-manifest\.mjs/, 'echo skipped'), 'verify-update-manifest');
  return broken;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const stable = read('.github/workflows/release.yml');
  const dev = read('.github/workflows/dev-release.yml');
  const all = [
    ...problems(stable, 'stable').map((p) => `release.yml: ${p}`),
    ...problems(dev, 'dev').map((p) => `dev-release.yml: ${p}`),
    ...configProblems(JSON.parse(read('brand.json')), JSON.parse(read('apps/desktop/src-tauri/tauri.conf.json'))),
    ...selfTest(stable, dev),
  ];
  if (all.length) {
    for (const p of all) console.error(`release workflows: ${p}`);
    process.exit(1);
  }
  console.log('release workflows ok: stable releases are never published by a workflow (drafts only, a failed one is deleted); Dev prereleases are published only when the repository variable DEV_CHANNEL_PUBLISH is true; two update keys in protected Environments, least permissions, secrets only in the steps that use them, no pull_request or tag trigger, signed and attested, signatures checked against the files, standard runners, approved pinned actions');
}
