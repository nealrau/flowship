// Check 8.17, the owner's go-live command (scripts/go-live.sh), run with
// stand-ins for pbpaste, pbcopy, vercel, node (the setup command) and curl in
// a temp folder: PATH holds only that folder and /usr/bin:/bin, so the real
// setup command, Stripe, Vercel and the network can never be reached. It takes
// only a restricted live key (rk_live_), refuses a secret key with the reason
// and a test key, sends each setting to Vercel with its value on stdin (never
// on a command line), deletes the secret file, clears the clipboard, deploys,
// says whether Premium is open or what is missing, can be run again, and
// never prints a key or a secret.
//   node --test services/cloud/test/golive.test.mjs

import './guard.mjs';
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, '..', '..', '..');
const script = join(repo, 'scripts', 'go-live.sh');
const deployScript = join(repo, 'scripts', 'cloud-deploy.sh');
const cloud = join(repo, 'services', 'cloud');

// Stand-in keys are joined at run time, so no key-shaped text sits in this
// file: GitHub's push protection refuses a push that holds one, stand-in or not.
const KEY = 'rk_' + 'live_standinRESTRICTED0123456789abcdef';
const SECRET = 'whsec_' + 'standinSIGNING0123456789abcdef';
const PROVIDER = 'sk-or-' + 'v1-standinPROVIDER0123456789abcdef0123456789';
const ANTHROPIC = 'sk-' + 'ant-api03-standinANTHROPIC0123456789abcdef0123';
const OPENAI = 'sk-' + 'proj-standinOPENAI0123456789abcdef0123456789';
/** The three model providers' keys, in the order go-live asks for them. */
const PROVIDERS = [PROVIDER, ANTHROPIC, OPENAI];
/** The three keys as go-live sends them: sensitive, under the owner's names. */
const SENT_PROVIDERS = [
  ['OPENROUTER_KEY', 'sensitive', PROVIDER],
  ['ANTHROPIC_KEY', 'sensitive', ANTHROPIC],
  ['OPENAI_KEY', 'sensitive', OPENAI],
];

const STANDINS = {
  // The clipboard: what pbcopy last wrote. The owner copies the next value in queue (one per line) at
  // once when the clipboard is empty, and otherwise after the current one has been read twice.
  pbpaste: `#!/bin/sh
CLIP="$STANDIN/clip"; QUEUE="$STANDIN/queue"; READS="$STANDIN/reads"
next() { head -1 "$QUEUE" > "$CLIP"; tail -n +2 "$QUEUE" > "$QUEUE.tmp"; mv "$QUEUE.tmp" "$QUEUE"; echo 0 > "$READS"; }
if [ -s "$QUEUE" ]; then
  if [ ! -s "$CLIP" ]; then next
  else
    n=$(( $(cat "$READS" 2>/dev/null || echo 0) + 1 ))
    if [ "$n" -ge 2 ]; then next; else echo "$n" > "$READS"; fi
  fi
fi
cat "$CLIP" 2>/dev/null
`,
  pbcopy: `#!/bin/sh
cat > "$STANDIN/clip"
`,
  // Vercel: records every command line, keeps settings by name, and takes values on stdin.
  vercel: `#!/bin/sh
printf '%s\\n' "$*" >> "$STANDIN/vercel.argv"
case "$1 $2" in
  "env ls") echo "Vercel CLI 39.0.0"; echo " name   value   environments   created"; while read -r n; do [ -n "$n" ] && echo " $n   Encrypted   Production   1m ago"; done < "$STANDIN/have"; exit 0 ;;
  "env add")
    value="$(cat)"; kind=plain
    # A Vercel CLI that fails and echoes what it was given (the output must never reach the screen).
    if [ -n "$STANDIN_ENV_ADD_FAIL_NAME" ] && [ "$3" = "$STANDIN_ENV_ADD_FAIL_NAME" ]; then exit 1; fi
    if [ -n "$STANDIN_ENV_ADD_FAIL" ]; then printf 'Error: could not add %s=%s\\n' "$3" "$value"; exit 1; fi
    case " $* " in *" --sensitive "*) kind=sensitive ;; esac
    printf '%s|%s|%s\\n' "$3" "$kind" "$value" >> "$STANDIN/env.got"
    grep -qx "$3" "$STANDIN/have" || echo "$3" >> "$STANDIN/have"
    echo "Added Environment Variable $3 to Project flowship-cloud"; exit 0 ;;
esac
case "$1" in
  link) echo "Linked to veramast/flowship-cloud"; exit 0 ;;
  project)
    # The project's details; a connected Git repository when STANDIN_GIT_REPO is set.
    echo "  General"; echo "    Name        flowship-cloud"; echo "    Framework   Other"
    [ -n "$STANDIN_GIT_REPO" ] && echo "    Git Repository  github.com/example/flowship"
    exit "\${STANDIN_INSPECT_CODE:-0}" ;;
  deploy)
    # What was deployed: the folder, and the brand.json copy in it.
    pwd > "$STANDIN/deploy.cwd"
    [ -f brand.json ] && cp brand.json "$STANDIN/deployed-brand.json"
    [ -n "$STANDIN_DEPLOY_SLEEP" ] && sleep "$STANDIN_DEPLOY_SLEEP"
    echo "Production: https://flowship-cloud-standin.vercel.app"; exit "\${STANDIN_DEPLOY_CODE:-0}" ;;
esac
exit 3
`,
  // The setup command: records what it was given, asks its one question, writes the secret file.
  node: `#!/bin/sh
printf '%s' "$STRIPE_SECRET_KEY" > "$STANDIN/setup.key"
printf 'STRIPE_LIVE=%s PUBLIC_URL=%s SITE_URL=%s\\n' "$STRIPE_LIVE" "$PUBLIC_URL" "$SITE_URL" > "$STANDIN/setup.env"
printf '%s\\n' "$*" > "$STANDIN/setup.argv"
printf 'Type yes to go on: '
read -r answer
printf '%s\\n' "$answer" > "$STANDIN/setup.answer"
code="\${STANDIN_SETUP_CODE:-0}"
if [ "$answer" = "yes" ] && [ "$code" = "0" ]; then
  file=""; prev=""
  for a in "$@"; do [ "$prev" = "--secret-file" ] && file="$a"; prev="$a"; done
  if [ -n "$STANDIN_ENDPOINT_EXISTS" ]; then
    echo "The webhook endpoint we_1 exists and listens to every event the service needs."
  else
    ( umask 077; printf '%s\\n' "$STANDIN_SECRET" > "$file" )
    echo "Created the webhook endpoint we_1. Wrote its signing secret to $file (not shown)."
  fi
  echo ""
  echo "STRIPE_PRICE_ID=price_live_standin1"
  echo "STRIPE_PORTAL_CONFIGURATION=bpc_live_standin1"
  echo "Nothing is missing on Stripe's side."
  exit 0
fi
echo "Still missing:"; echo "- something"; exit 3
`,
  curl: `#!/bin/sh
printf '%s\\n' "$*" >> "$STANDIN/curl.argv"
cat "$STANDIN/health"
`,
};

/** A temp folder with the stand-ins; `have` lists the settings Vercel has already. */
function standins({ queue = [], have = [], health = '{"ok":true,"premium":true}' } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'flowship-golive-'));
  const bin = join(dir, 'bin');
  mkdirSync(bin);
  for (const [name, body] of Object.entries(STANDINS)) {
    writeFileSync(join(bin, name), body);
    chmodSync(join(bin, name), 0o755);
  }
  writeFileSync(join(dir, 'queue'), queue.map((v) => `${v}\n`).join(''));
  writeFileSync(join(dir, 'clip'), '');
  writeFileSync(join(dir, 'have'), have.map((v) => `${v}\n`).join(''));
  writeFileSync(join(dir, 'health'), health);
  // The scripts' work folders go here (TMPDIR), so a test can see that none is left behind.
  const tmp = join(dir, 'tmp');
  mkdirSync(tmp);
  return { dir, bin, tmp, read: (f) => (existsSync(join(dir, f)) ? readFileSync(join(dir, f), 'utf8') : ''), close: () => rmSync(dir, { recursive: true, force: true }) };
}

/** Runs the command as the owner would, typing `answer` at the setup question. */
function run(s, { answer = 'yes', env = {}, file = script, args = [] } = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn('/bin/sh', [file, ...args], { env: { PATH: `${s.bin}:/usr/bin:/bin`, STANDIN: s.dir, STANDIN_SECRET: SECRET, FLOWSHIP_KEY_WAIT: '3', TMPDIR: s.tmp, ...env }, stdio: ['pipe', 'pipe', 'pipe'] });
    let out = '';
    child.stdout.on('data', (d) => (out += d));
    child.stderr.on('data', (d) => (out += d));
    const timer = setTimeout(() => {
      child.kill();
      reject(new Error('go-live did not finish within 30 s'));
    }, 30_000);
    child.on('close', (code) => {
      clearTimeout(timer);
      resolve({ code, out });
    });
    child.stdin.end(`${answer}\n`);
  });
}
const sent = (s) =>
  s
    .read('env.got')
    .split('\n')
    .filter(Boolean)
    .map((l) => l.split('|'));

test('the whole way: the restricted key, the setup, the settings to Vercel, the three provider keys, deploy, and Premium open', async () => {
  const s = standins({ queue: [KEY, ...PROVIDERS], have: ['SESSION_SECRET', 'GOOGLE_CLIENT_ID', 'GOOGLE_CLIENT_SECRET', 'PUBLIC_URL', 'SITE_URL', 'ALLOWED_ORIGINS', 'SUPABASE_URL', 'SUPABASE_PUBLISHABLE_KEY', 'FLOWSHIP_DB_TOKEN'] });
  try {
    const { code, out } = await run(s);
    assert.equal(code, 0, out);
    assert.deepEqual(sent(s), [
      // Gathered first, sent last: the Stripe key and live mode at the end, after the model key.
      ['NODEJS_HELPERS', 'plain', '0'],
      ['STRIPE_PRICE_ID', 'plain', 'price_live_standin1'],
      ['STRIPE_PORTAL_CONFIGURATION', 'plain', 'bpc_live_standin1'],
      ['STRIPE_WEBHOOK_SECRET', 'sensitive', SECRET],
      ...SENT_PROVIDERS,
      ['STRIPE_SECRET_KEY', 'sensitive', KEY],
      ['STRIPE_LIVE', 'plain', 'yes'],
    ]);
    // Nothing was sent before everything was gathered: the provider keys were asked for, one after another, before the first send.
    const asked = ['Step 3: the OpenRouter key.', 'Step 3: the Anthropic key.', 'Step 3: the OpenAI key.', 'Step 4: the settings for Vercel'].map((l) => out.indexOf(l));
    assert.ok(asked.every((at, i) => at >= 0 && (i === 0 || at > asked[i - 1])), out);
    // The key reached the setup command only through its environment, with live mode and the two addresses.
    assert.equal(s.read('setup.key'), KEY);
    assert.equal(s.read('setup.env').trim(), 'STRIPE_LIVE=yes PUBLIC_URL=https://api.flowship.figmentimaginative.com SITE_URL=https://flowship.figmentimaginative.com');
    assert.equal(s.read('setup.answer').trim(), 'yes', 'the owner answered its one question');
    const secretFile = s.read('setup.argv').trim().split(' ').at(-1);
    assert.match(s.read('setup.argv'), /stripe-live-setup\.mjs --secret-file /);
    assert.ok(!existsSync(secretFile), 'the secret file is deleted');
    // Never a value on a command line or in the output.
    const argv = s.read('vercel.argv') + s.read('setup.argv') + s.read('curl.argv');
    for (const value of [KEY, SECRET, ...PROVIDERS]) {
      assert.ok(!out.includes(value), 'not in the output');
      assert.ok(!argv.includes(value), 'not on a command line');
    }
    assert.ok(s.read('vercel.argv').split('\n').filter(Boolean).every((l) => l.endsWith('--scope veramast')), 'every Vercel command for the team');
    assert.match(s.read('vercel.argv'), /^deploy --prod --yes --scope veramast$/m);
    // The deploy carried the repository's brand.json, and left no copy behind.
    assert.equal(s.read('deploy.cwd').trim(), cloud);
    assert.equal(s.read('deployed-brand.json'), readFileSync(join(repo, 'brand.json'), 'utf8'));
    assert.ok(!existsSync(join(cloud, 'brand.json')), 'the copy is removed after the deploy');
    assert.equal(s.read('clip'), '', 'the clipboard is cleared');
    assert.match(out, /Step 6: Premium is open \(https:\/\/api\.flowship\.figmentimaginative\.com\/health says so\)\.\n$/);
    assert.match(out, /Checked: no Git repository is connected to the project/);
    assert.match(out, /turn off Universal Clipboard \(Handoff\) and any clipboard-history app/);
  } finally {
    s.close();
  }
});

test('a secret key (sk_live_) is refused with the reason, and a test key too; nothing is sent and the clipboard is cleared', async () => {
  for (const [key, reason] of [
    ['sk_' + 'live_standinSECRET0123456789abcdef', /Refused: that is a secret key \(sk_live_\)\. Use a restricted key \(rk_live_\): a restricted key limits what a leak can do\./],
    ['rk_' + 'test_standinTEST0123456789abcdef', /Refused: that is a test key\. Going live needs a restricted LIVE key \(rk_live_\)\./],
    ['sk_' + 'test_standinTEST0123456789abcdef', /Refused: that is a test key\./],
  ]) {
    const s = standins({ queue: [key] });
    try {
      const { code, out } = await run(s);
      assert.equal(code, 1);
      assert.match(out, reason);
      assert.ok(!out.includes(key), 'the key is never printed');
      assert.equal(s.read('env.got'), '', 'nothing was sent');
      assert.equal(s.read('setup.key'), '', 'the setup command never ran');
      assert.equal(s.read('clip'), '');
    } finally {
      s.close();
    }
  }
});

test('the key patterns: a publishable key or a cut key is not taken; no key in time stops plainly', async () => {
  const s = standins({ queue: ['pk_live_standin0123456789abcdef'] });
  try {
    const { code, out } = await run(s);
    assert.equal(code, 1);
    assert.match(out, /That is a publishable key \(pk_\)\./);
    assert.match(out, /No key was copied within 3 seconds\. Nothing more was sent\./);
    assert.equal(s.read('env.got'), '');
  } finally {
    s.close();
  }
});

test('when the setup command does not finish (no "yes"), nothing is sent to Vercel', async () => {
  const s = standins({ queue: [KEY] });
  try {
    const { code, out } = await run(s, { answer: 'no' });
    assert.equal(code, 1);
    assert.match(out, /Nothing was sent to Vercel\./);
    assert.equal(s.read('env.got'), '');
    assert.ok(!out.includes(KEY));
  } finally {
    s.close();
  }
});

test('run again when everything is set: the done steps say so, it deploys, and it names what Vercel lacks when Premium is not open', async () => {
  const all = ['SESSION_SECRET', 'GOOGLE_CLIENT_ID', 'PUBLIC_URL', 'SITE_URL', 'ALLOWED_ORIGINS', 'SUPABASE_URL', 'SUPABASE_PUBLISHABLE_KEY', 'FLOWSHIP_DB_TOKEN', 'STRIPE_SECRET_KEY', 'STRIPE_WEBHOOK_SECRET', 'STRIPE_PRICE_ID', 'STRIPE_PORTAL_CONFIGURATION', 'STRIPE_LIVE', 'UPSTREAM_API_KEY', 'ANTHROPIC_KEY', 'OPENAI_KEY', 'NODEJS_HELPERS'];
  const s = standins({ have: all, health: '{"ok":true,"premium":false}' });
  try {
    const { code, out } = await run(s);
    assert.equal(code, 0, out);
    assert.match(out, /Steps 1 and 2: Stripe is set up in Vercel already/);
    // OpenRouter's key under its older name (UPSTREAM_API_KEY) counts as there.
    for (const who of ['OpenRouter', 'Anthropic', 'OpenAI']) assert.match(out, new RegExp(`Step 3: Vercel has the ${who} key already\\.`));
    assert.equal(s.read('env.got'), '', 'nothing sent twice');
    assert.equal(s.read('setup.key'), '', 'no key was asked for');
    assert.match(s.read('vercel.argv'), /^deploy --prod --yes --scope veramast$/m);
    assert.match(out, /Step 6: the service runs, but Premium is not open yet\. Vercel lacks: GOOGLE_CLIENT_SECRET\.\n$/);
  } finally {
    s.close();
  }
});

test('the endpoint existed already and Vercel lacks its signing secret: it waits for the secret on the clipboard, sends it, never shows it', async () => {
  // Stripe returns an endpoint's signing secret only when the endpoint is made, so the setup command
  // cannot write it for an endpoint that exists; the owner copies it from the endpoint's page instead.
  const s = standins({ queue: [KEY, '', 'whsec_' + 'local_standin0123456789abcdef', SECRET, ...PROVIDERS] });
  try {
    const { code, out } = await run(s, { env: { STANDIN_ENDPOINT_EXISTS: '1', FLOWSHIP_KEY_WAIT: '10' } });
    assert.equal(code, 0, out);
    assert.match(out, /Waiting for the webhook endpoint's signing secret\. In Stripe \(live mode, Developers, Webhooks\), open the endpoint for https:\/\/api\.flowship\.figmentimaginative\.com\/stripe\/webhook/);
    assert.match(out, /That is a local signing secret \(whsec_local_\), not the endpoint's\./);
    assert.deepEqual(sent(s), [
      // Gathered first, sent last: the Stripe key and live mode at the end, after the model key.
      ['NODEJS_HELPERS', 'plain', '0'],
      ['STRIPE_PRICE_ID', 'plain', 'price_live_standin1'],
      ['STRIPE_PORTAL_CONFIGURATION', 'plain', 'bpc_live_standin1'],
      ['STRIPE_WEBHOOK_SECRET', 'sensitive', SECRET],
      ...SENT_PROVIDERS,
      ['STRIPE_SECRET_KEY', 'sensitive', KEY],
      ['STRIPE_LIVE', 'plain', 'yes'],
    ]);
    for (const value of [KEY, SECRET, ...PROVIDERS]) assert.ok(!out.includes(value), 'not in the output');
    assert.equal(s.read('clip'), '', 'the clipboard is cleared');
  } finally {
    s.close();
  }
});

test('the deploy command alone (for the lead\u2019s first deployment): it copies brand.json in, deploys to production, and removes the copy, also when the deploy fails', async () => {
  // The team and the project are the same as the go-live command's.
  const top = (file, name) => readFileSync(file, 'utf8').match(new RegExp(`^${name}="\\$\\{${name}:-([^}]+)\\}"$|^${name}="([^"$]+)"$`, 'm')).slice(1).find(Boolean);
  for (const name of ['VERCEL_SCOPE', 'VERCEL_PROJECT']) assert.equal(top(deployScript, name), top(script, name), name);
  for (const code of ['0', '1']) {
    const s = standins();
    try {
      const { code: exit, out } = await run(s, { file: deployScript, env: { STANDIN_DEPLOY_CODE: code } });
      assert.equal(exit, Number(code), out);
      assert.equal(s.read('vercel.argv').trim().split('\n').at(-1), 'deploy --prod --yes --scope veramast');
      assert.equal(s.read('deployed-brand.json'), readFileSync(join(repo, 'brand.json'), 'utf8'));
      assert.ok(!existsSync(join(cloud, 'brand.json')), 'no copy is left in services/cloud');
      if (code === '0') assert.match(out, /Deployed to production\.\n$/);
      else assert.match(out, /The Vercel CLI did not deploy \(exit 1\)/);
    } finally {
      s.close();
    }
  }
});

/**
 * Starts a script in its own process group, as a terminal does, and returns a handle: `out()` so far,
 * `until(text)`, `interrupt()` (Ctrl+C: SIGINT to the whole group) and `exited` ({code, signal, at}).
 */
function startGroup(s, file, { env = {}, cwd } = {}) {
  const child = spawn('/bin/sh', [file], { cwd, detached: true, env: { PATH: `${s.bin}:/usr/bin:/bin`, STANDIN: s.dir, STANDIN_SECRET: SECRET, FLOWSHIP_KEY_WAIT: '60', TMPDIR: s.tmp, ...env }, stdio: ['pipe', 'pipe', 'pipe'] });
  let out = '';
  child.stdout.on('data', (d) => (out += d));
  child.stderr.on('data', (d) => (out += d));
  const exited = new Promise((resolve) => child.on('close', (code, signal) => resolve({ code, signal, at: Date.now() })));
  return {
    out: () => out,
    exited,
    async until(text, ms = 10_000) {
      const deadline = Date.now() + ms;
      while (!out.includes(text)) {
        if (Date.now() > deadline) throw new Error(`no "${text}" in: ${out}`);
        await new Promise((r) => setTimeout(r, 20));
      }
    },
    interrupt() {
      process.kill(-child.pid, 'SIGINT');
      return Date.now();
    },
  };
}

test('Ctrl+C while go-live waits for the key stops it at once: nothing is sent, a key copied later is not taken, no file is left', async () => {
  const s = standins();
  try {
    const g = startGroup(s, script);
    await g.until('Waiting for the restricted live key');
    const at = g.interrupt();
    // The owner copies a live key just after pressing Ctrl+C.
    writeFileSync(join(s.dir, 'clip'), KEY);
    const { code, at: done } = await g.exited;
    assert.equal(code, 130, g.out());
    assert.ok(done - at < 2500, `stopped in ${done - at} ms`);
    assert.equal(s.read('env.got'), '', 'nothing was sent');
    assert.equal(s.read('setup.key'), '', 'the setup never ran');
    assert.deepEqual(readdirSync(s.tmp), [], 'no work folder is left');
    assert.ok(!g.out().includes(KEY));
  } finally {
    s.close();
  }
});

test('Ctrl+C during the deploy stops the deploy command at once and removes its brand.json copy', async () => {
  const s = standins();
  try {
    const g = startGroup(s, deployScript, { env: { STANDIN_DEPLOY_SLEEP: '20' } });
    const deadline = Date.now() + 10_000;
    while (!existsSync(join(s.dir, 'deploy.cwd'))) {
      if (Date.now() > deadline) throw new Error(`the deploy did not start: ${g.out()}`);
      await new Promise((r) => setTimeout(r, 20));
    }
    const at = g.interrupt();
    const { code, at: done } = await g.exited;
    assert.equal(code, 130, g.out());
    assert.ok(done - at < 2500, `stopped in ${done - at} ms`);
    assert.ok(!existsSync(join(cloud, 'brand.json')), 'the copy is removed');
  } finally {
    s.close();
  }
});

test('Ctrl+C while the Stripe test key script waits stops it at once, and nothing is saved', async () => {
  const s = standins();
  // A copy of the script in its own folder, so its .env (which it must never write here) would land in the test's folder.
  const root = join(s.dir, 'root');
  mkdirSync(join(root, 'scripts'), { recursive: true });
  writeFileSync(join(root, 'scripts', 'stripe-test-key.sh'), readFileSync(join(repo, 'scripts', 'stripe-test-key.sh')));
  writeFileSync(join(root, '.env.example'), 'STRIPE_SECRET_KEY=\n');
  try {
    const g = startGroup(s, join(root, 'scripts', 'stripe-test-key.sh'), { env: { FLOWSHIP_KEY_WAIT: '60' } });
    await g.until('Waiting for the key');
    const at = g.interrupt();
    writeFileSync(join(s.dir, 'clip'), 'sk_' + 'test_standinTEST0123456789abcdef');
    const { code, at: done } = await g.exited;
    assert.equal(code, 130, g.out());
    assert.ok(done - at < 2500, `stopped in ${done - at} ms`);
    assert.ok(!existsSync(join(root, '.env')), 'nothing was saved');
  } finally {
    s.close();
  }
});

test('a Vercel CLI that fails and echoes its input: go-live shows only its own sentence and the exit code, never a value', async () => {
  for (const keep of [false, true]) {
    const s = standins({ queue: [KEY, ...PROVIDERS] });
    try {
      const { code, out } = await run(s, { env: { STANDIN_ENV_ADD_FAIL: '1', FLOWSHIP_KEY_WAIT: '10' }, args: keep ? ['--keep-log'] : [] });
      assert.equal(code, 1, out);
      assert.match(out, /The Vercel CLI did not do it \(vercel env add, exit 1\)\. Its output is not shown/);
      for (const value of [KEY, SECRET, ...PROVIDERS]) assert.ok(!out.includes(value), 'no value in the output');
      if (keep) {
        // Kept on request: a file only the owner can read, with the raw output in it.
        const kept = /kept in (\S+go-live\.log)/.exec(out)?.[1];
        assert.ok(kept && existsSync(kept), out);
        assert.equal(statSync(kept).mode & 0o777, 0o600);
        assert.equal(statSync(dirname(kept)).mode & 0o777, 0o700);
        rmSync(dirname(kept), { recursive: true, force: true });
      } else {
        assert.deepEqual(readdirSync(s.tmp), [], 'the raw log is removed when it ends');
      }
    } finally {
      s.close();
    }
  }
});

test('a Git repository connected to the Vercel project stops go-live before anything: no key asked, nothing sent', async () => {
  for (const [env, reason] of [
    [{ STANDIN_GIT_REPO: '1' }, /Stopped: the Vercel project flowship-cloud has a Git repository connected, so a push would deploy it/],
    [{ STANDIN_INSPECT_CODE: '1' }, /Stopped: the project could not be read, so it is not known whether a Git repository is connected\./],
  ]) {
    const s = standins({ queue: [KEY, ...PROVIDERS] });
    try {
      const { code, out } = await run(s, { env });
      assert.equal(code, 1, out);
      assert.match(out, reason);
      assert.match(out, /Nothing was sent\./);
      assert.equal(s.read('env.got'), '');
      assert.equal(s.read('setup.key'), '', 'no key was asked for');
      assert.doesNotMatch(s.read('vercel.argv'), /^deploy/m);
    } finally {
      s.close();
    }
  }
});

test('a send that fails stops go-live: it names what is in place, live mode is not sent, and nothing is deployed', async () => {
  const s = standins({ queue: [KEY, ...PROVIDERS] });
  try {
    const { code, out } = await run(s, { env: { STANDIN_ENV_ADD_FAIL_NAME: 'STRIPE_SECRET_KEY' } });
    assert.equal(code, 1, out);
    assert.match(out, /Stopped: Vercel did not take STRIPE_SECRET_KEY\. In place now from this run: NODEJS_HELPERS, STRIPE_PRICE_ID, STRIPE_PORTAL_CONFIGURATION, STRIPE_WEBHOOK_SECRET, OPENROUTER_KEY, ANTHROPIC_KEY, OPENAI_KEY\. Nothing is live: no deployment was made/);
    assert.deepEqual(sent(s).map(([name]) => name), ['NODEJS_HELPERS', 'STRIPE_PRICE_ID', 'STRIPE_PORTAL_CONFIGURATION', 'STRIPE_WEBHOOK_SECRET', 'OPENROUTER_KEY', 'ANTHROPIC_KEY', 'OPENAI_KEY']);
    assert.doesNotMatch(s.read('vercel.argv'), /^deploy/m, 'not deployed');
    for (const value of [KEY, SECRET, ...PROVIDERS]) assert.ok(!out.includes(value));
  } finally {
    s.close();
  }
});


test('each provider key is taken only as its own kind: another provider\u2019s key or a Stripe key is not taken; a key Vercel has is skipped', async () => {
  // Vercel has Stripe and the OpenRouter key; the owner first copies the OpenAI key while the Anthropic key is asked for.
  const stripe = ['STRIPE_SECRET_KEY', 'STRIPE_WEBHOOK_SECRET', 'STRIPE_PRICE_ID', 'STRIPE_PORTAL_CONFIGURATION', 'STRIPE_LIVE', 'OPENROUTER_KEY'];
  const s = standins({ queue: [OPENAI, ANTHROPIC, PROVIDER, 'sk-' + 'ant-cut', OPENAI], have: stripe });
  try {
    const { code, out } = await run(s, { env: { FLOWSHIP_KEY_WAIT: '15' } });
    assert.equal(code, 0, out);
    assert.match(out, /Step 3: Vercel has the OpenRouter key already\./);
    assert.match(out, /That is not an Anthropic key\. Copy the Anthropic key \(sk-ant-\.\.\.\)\./);
    assert.match(out, /That is not an OpenAI key\. Copy the OpenAI key \(sk-\.\.\., not sk-or- or sk-ant-\)\./);
    assert.deepEqual(sent(s), [
      ['NODEJS_HELPERS', 'plain', '0'],
      ['ANTHROPIC_KEY', 'sensitive', ANTHROPIC],
      ['OPENAI_KEY', 'sensitive', OPENAI],
    ]);
    for (const value of PROVIDERS) assert.ok(!out.includes(value), 'not in the output');
    assert.equal(s.read('clip'), '', 'the clipboard is cleared');
  } finally {
    s.close();
  }
});

test('Premium open without a provider key: it names the missing key, never a value', async () => {
  const all = ['SESSION_SECRET', 'GOOGLE_CLIENT_ID', 'GOOGLE_CLIENT_SECRET', 'PUBLIC_URL', 'SITE_URL', 'ALLOWED_ORIGINS', 'SUPABASE_URL', 'SUPABASE_PUBLISHABLE_KEY', 'FLOWSHIP_DB_TOKEN', 'STRIPE_SECRET_KEY', 'STRIPE_WEBHOOK_SECRET', 'STRIPE_PRICE_ID', 'STRIPE_PORTAL_CONFIGURATION', 'STRIPE_LIVE', 'OPENROUTER_KEY', 'ANTHROPIC_KEY', 'OPENAI_KEY', 'NODEJS_HELPERS'];
  const s = standins({ have: all, health: '{"ok":true,"premium":true,"providersMissing":["OPENAI_KEY"]}' });
  try {
    const { code, out } = await run(s);
    assert.equal(code, 0, out);
    assert.match(out, /Step 6: Premium is open .*\nThe service runs without these provider keys: OPENAI_KEY\. Premium uses the others\.\n$/);
  } finally {
    s.close();
  }
});
