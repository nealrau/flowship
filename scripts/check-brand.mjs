// The app's name and the names of the models it runs live in brand.json.
//
// 1. The Tauri config, which cannot import it, says the same app name.
// 2. The "models" block (decision L42) holds every model name once: our name,
//    the real model it runs on, its size, and its id here or on Premium.
// 3. Every model name a person sees in the app, the site and the service comes
//    from brand.json: no code outside the readers types one of our names, and a
//    real model's name (Parakeet, Whisper, Qwen, Phonon) appears in what people
//    see only in a "Runs on" line, the credits and licences, the pinned
//    download list, or a fallback that brand.json overrides.
// 4. The pages people read (README, docs, owner steps) put our name first, with
//    the real one in brackets the first time; the technical pages
//    (architecture, benchmarks, the decision log) keep the real names where
//    they describe files and give our name at least once.
// 5. The service's two Premium ids equal brand.json's, and the old ids appear
//    nowhere (the owner's notes, which record the rename, excepted).
// 6. (L51) No text a person reads calls a model FlowShip's, Flow's own, ours or
//    "my own" unless brand.json says FlowShip made it (it made none); every
//    screen that offers or shows Premium says where Premium's models come
//    from and every company on the way (the route sentence); and a component
//    where a person chooses or downloads a model shows its "Runs on" line.
// Before the scan, the rules are checked against lines they must catch and
// lines they must pass, as check-prompts.mjs does.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const root = new URL('..', import.meta.url).pathname;
const brand = JSON.parse(readFileSync(join(root, 'brand.json'), 'utf8'));
const errors = [];

/* ------------------------------------------------------------- 1. app name */

const confPath = join(root, 'apps/desktop/src-tauri/tauri.conf.json');
if (existsSync(confPath)) {
  const conf = JSON.parse(readFileSync(confPath, 'utf8'));
  if (conf.productName !== brand.name) errors.push(`productName ${conf.productName} != brand.name ${brand.name}`);
  if (conf.identifier !== brand.bundleId) errors.push(`identifier ${conf.identifier} != brand.bundleId ${brand.bundleId}`);
}

/* ------------------------------------------------------- 2. the models block */

const models = brand.models ?? {};
// The "premiumRoute" entry names companies, not a model.
const named = Object.fromEntries(Object.entries(models).filter(([key]) => key !== 'premiumRoute'));
const open = Object.values(named).filter((m) => m.local);
const premium = Object.values(named).filter((m) => m.id);
const routes = models.premiumRoute?.routes ?? [];
/** True only if brand.json says FlowShip made one of the models (none today). */
const MADE_BY_FLOWSHIP = Object.values(named).some((m) => m.maker === brand.name);
{
  const names = Object.values(named).map((m) => m.name);
  if (new Set(names).size !== names.length) errors.push('brand.json: two models share a name.');
  for (const [key, m] of Object.entries(named)) {
    if (!m.name || !m.for || !m.maker || !m.runsOn) errors.push(`brand.json: the model "${key}" needs a name, what it is for, the real model it runs on and its maker.`);
    if (m.local && !m.size) errors.push(`brand.json: the open model "${key}" needs its size.`);
    // A Premium model names every real model it can run on, its maker, and the id each provider is asked for.
    if (m.id && !(Array.isArray(m.realModels) && m.realModels.length && m.realModels.every((r) => r.runsOn && r.maker && r.upstream && Object.keys(r.upstream).length))) {
      errors.push(`brand.json: the Premium model "${key}" needs realModels: each real model it can run on, its maker, and the id each provider is asked for.`);
    }
    if (m.id && Array.isArray(m.realModels) && m.realModels.some((r) => !m.runsOn.includes(r.runsOn))) errors.push(`brand.json: "${key}" must name every real model it runs on in runsOn.`);
    if (!m.local && !m.id) errors.push(`brand.json: the model "${key}" is neither an open model (local) nor a Premium one (id).`);
  }
  for (const key of ['flagship', 'clipper']) if (!models[key]?.id) errors.push(`brand.json: Premium needs "${key}" with its id.`);
  // Every route: from FlowShip's service, through each company in between, to the maker of the models it serves.
  // Each provider a real model names has a route, and each route serves both tiers.
  if (!routes.length) errors.push('brand.json: premiumRoute must list every route a Premium request can take.');
  for (const r of routes) {
    const route = r.route ?? [];
    if (route.length < 2 || route[0]?.company !== brand.name) errors.push(`brand.json: premiumRoute's ${r.provider} route must start at ${brand.name}'s service.`);
    for (const m of premium) {
      const served = (m.realModels ?? []).filter((x) => x.upstream?.[r.provider]);
      if (served.length !== 1) errors.push(`brand.json: "${m.name}" needs exactly one real model for the ${r.provider} route.`);
      else if (route.at(-1)?.company !== served[0].maker) errors.push(`brand.json: premiumRoute's ${r.provider} route must end at the maker of the models it serves (${served[0].maker}).`);
    }
  }
  for (const m of premium) for (const x of m.realModels ?? []) for (const p of Object.keys(x.upstream ?? {})) if (!routes.some((r) => r.provider === p)) errors.push(`brand.json: "${m.name}" runs on ${x.runsOn} through ${p}, which premiumRoute does not list.`);
}

/** Our names, as words ("Sounder" covers "Sounder Europe"). */
const OUR_WORDS = [...new Set(Object.values(named).map((m) => m.name.split(' ')[0]))];
/** Each real model family ("Parakeet") and the names of ours that run on it. */
const FAMILIES = new Map();
for (const m of open) {
  const family = m.runsOn.split(' ')[0].replace(/\d.*$/, '');
  FAMILIES.set(family, [...(FAMILIES.get(family) ?? []), m.name]);
}
// "Whispering" (an app) and "Whisper-level speech" are not the model.
const word = (w) => new RegExp(`\\b${w}(?![a-z]|-[a-z])`);
const RAW = new RegExp(`\\b(${[...FAMILIES.keys()].join('|')})(?![a-z]|-[a-z])`);
const OURS = new RegExp(`\\b(${OUR_WORDS.join('|')})\\b`);
// Built from parts so this file does not hold the old ids itself.
const OLD_ID = new RegExp(`\\bflow-${'premium'}(-fast)?\\b`);

/* --------------------------------------------------- 3. what the code shows */

// A raw name is fine on a line that is one of these.
const RAW_ALLOWED = [
  /runs ?on|runsOn|runs_on/i, // the "Runs on" line
  /credit|licen[cs]e|CC-BY|Apache|\bMIT\b|By NVIDIA|By Alibaba|NOTICE/, // credits and licences
  /huggingface\.co|pinned/, // the pinned download list
  /\breal\s*:|\bshown\(|\bwith_real\(|\bshownName\(|\bwithReal\(/, // the real name kept next to the id, or a fallback brand.json overrides
];
// The pinned download list keeps each file's real name (`name:`); the app shows `shown()` of it.
const PINNED_LIST = 'apps/desktop/src-tauri/src/device/deps.rs';
// The files that read brand.json for the others.
const READERS = new Set(['apps/desktop/src-tauri/src/brand.rs', 'apps/desktop/src/lib/model-names.ts', 'apps/site/src/brand.ts', 'services/cloud/src/models.mjs']);

/** The line without comments, string-free identifiers, paths and ids. */
function visible(line) {
  let s = line;
  if (/^\s*(\/\/|\*|\/\*|#\[)/.test(s)) return '';
  // An enum variant alone on its line (`Phonon,`) is an identifier.
  if (/^\s*[A-Z]\w*\s*(,|=>.*|\{|\(.*)?\s*$/.test(s) && !/["'`]/.test(s)) return '';
  s = s.replace(/\/\*.*?\*\//g, ' ').replace(/(^|[^:])\/\/.*$/, '$1');
  // ids, paths, snake_case, kebab-case, SCREAMING_CASE and camelCase identifiers
  s = s.replace(/[A-Za-z0-9_.:/@-]*[_/:@-][A-Za-z0-9_.:/@-]*/g, ' ').replace(/\b[a-z]+[A-Z]\w*/g, ' ').replace(/\b[A-Z][a-z]+\d*[A-Z]\w*/g, ' ');
  return s;
}

/** Problems on one line of code a person may see the output of. */
export function codeLineProblems(rel, line) {
  const out = [];
  const shown = visible(line);
  if (!shown.trim()) return out;
  const pinned = rel === PINNED_LIST && /^\s*name: "/.test(line);
  if (RAW.test(shown) && !pinned && !RAW_ALLOWED.some((r) => r.test(line))) out.push(`${rel}: a real model name outside a "Runs on" line, the credits or the pinned list: ${line.trim().slice(0, 140)}`);
  if (!READERS.has(rel) && OURS.test(shown)) out.push(`${rel}: a model name typed here instead of read from brand.json: ${line.trim().slice(0, 140)}`);
  if (OLD_ID.test(line)) out.push(`${rel}: an old Premium id: ${line.trim().slice(0, 140)}`);
  return out;
}

/* ------------------------------------------------- 6. whose models they are */

/** Calling a model FlowShip's, Flow's own, ours or "my own" (Flow speaks as "I"). */
const OWNED = [
  /\bFlowShip[’']s (own )?([\w-]+ )?models?\b/,
  /\bFlow[’']s own ([\w-]+ ){0,2}models?\b/,
  /\b[Oo]ur (own )?([\w-]+ )?models?\b/,
  /\b[Mm]y (own|smaller|larger|lightest)( [\w-]+)? models?\b/,
];

/** The text without comments, for the ownership rule (apostrophes and hyphens kept). */
function withoutComments(line) {
  if (/^\s*(\/\/|\*|\/\*|#\[|\{\/\*)/.test(line)) return '';
  return line.replace(/\/\*.*?\*\//g, ' ').replace(/(^|[^:])\/\/.*$/, '$1');
}

/** A claim that a model is FlowShip's own, in one line or one page's prose. */
export function ownershipProblems(rel, text) {
  if (MADE_BY_FLOWSHIP) return [];
  const out = [];
  for (const r of OWNED) {
    const m = text.match(r);
    if (m) out.push(`${rel}: "${m[0]}" calls a model FlowShip's own; brand.json says who made it (say "Premium's models" or "open models that run on your Mac").`);
  }
  return out;
}

// The screens that offer Premium or show it as active. Each shows the route sentence
// (PREMIUM_ROUTE in the app, premiumRoute on the site), from brand.json through packages/ui/src/lib/premium-route.ts.
export const PREMIUM_SCREENS = [
  'apps/desktop/src/routes/main/account/account-section.tsx', // the Account and plan screen: the cards, Get Premium, "Premium is active"
  'apps/site/src/sections/pricing.tsx', // the site's pricing: the cards and Get Premium
  'apps/desktop/src/routes/main/agent/connect-clients.tsx', // where a page's text goes when Flow works in Chrome, Premium included
];
// Files that say "Premium" without offering it or showing it as active, and why.
const PREMIUM_NAMED_ONLY = new Map([
  ['packages/ui/src/PlanBadge.tsx', 'the badge and the three-line card; each screen that shows the card has the sentence under it'],
  ['apps/desktop/src/routes/main/account/plan-logo.tsx', 'the logo only'],
  ['apps/desktop/src/routes/main/account/name-with-plan.tsx', 'the badge next to a name'],
  ['apps/desktop/src/routes/main/account/plan-mark.tsx', 'the badge only'],
  ['apps/desktop/src/routes/main/index.tsx', "the sidebar's label for the Account screen, which has the sentence"],
  ['apps/desktop/src/routes/main/routes.ts', 'search keywords'],
]);
const ROUTE_SHOWN = /\{\s*(PREMIUM_ROUTE|premiumRoute)\s*\}/;
const UI = /^(apps\/desktop\/src|apps\/site\/src|packages\/ui\/src)\/.*\.tsx?$/;

/** A screen that mentions Premium to the person without the route sentence. */
export function premiumScreenProblems(rel, text) {
  if (!UI.test(rel) || PREMIUM_NAMED_ONLY.has(rel) || /\.test\.|\/bridge\/|\/lib\//.test(rel)) return [];
  const mentions = text.split('\n').some((l) => !/^\s*import /.test(l) && /\bPremium\b/.test(withoutComments(l)));
  if (!mentions && !PREMIUM_SCREENS.includes(rel)) return [];
  return ROUTE_SHOWN.test(text) ? [] : [`${rel}: says Premium but not where its models come from; show {PREMIUM_ROUTE} (the app) or {premiumRoute} (the site) here.`];
}

// Where a person chooses or downloads a model: each component there that shows a model's name shows its "Runs on" line.
export const CHOOSE_FILES = [
  'apps/desktop/src/routes/main/settings-sections.tsx',
  'apps/desktop/src/routes/onboarding/device-choice.tsx',
  'apps/desktop/src/routes/main/install-pass.tsx',
  'apps/desktop/src/routes/main/agent/voice-settings.tsx',
  'apps/desktop/src/routes/main/performance-settings.tsx',
];
// (`chosen` and `running` also name voices and keys in these files, so they are left to the helpers that use them.)
const SHOWS_MODEL_NAME = /\b(model|m|item|i|languageModel|speechModel)\.name\b/;

/** A component (a function named in capitals) that shows a model's name without its "Runs on" line. */
export function runsOnProblems(rel, text) {
  const out = [];
  const lines = text.split('\n');
  const starts = [];
  lines.forEach((l, i) => {
    const m = l.match(/^(?:export )?(?:default )?(?:function ([A-Za-z]\w*)|const ([A-Za-z]\w*) = )/);
    if (m) starts.push([i, m[1] ?? m[2]]);
  });
  starts.forEach(([at, name], k) => {
    if (!/^[A-Z]/.test(name)) return;
    const body = lines.slice(at, starts[k + 1]?.[0] ?? lines.length).map(withoutComments).join('\n');
    if (SHOWS_MODEL_NAME.test(body) && !/runsOn/.test(body)) out.push(`${rel}: ${name} shows a model's name without its "Runs on" line.`);
  });
  return out;
}

/* ------------------------------------------------------------- 4. the pages */

/** The page's prose: no code blocks, code spans or links' addresses. */
function prose(text) {
  return text
    .replace(/```[\s\S]*?```/g, ' ')
    .replace(/`[^`\n]*`/g, ' ')
    .replace(/https?:\/\/\S+/g, ' ');
}

/** Problems on one page. `technical`: our name once is enough. */
export function docProblems(rel, text, technical) {
  const out = [];
  const body = prose(text);
  for (const [family, names] of FAMILIES) {
    const raw = word(family);
    const first = body.search(raw);
    if (first < 0) continue;
    if (technical) {
      if (!names.some((n) => body.includes(n))) out.push(`${rel}: names ${family} but never ${names.join(' or ')}.`);
      continue;
    }
    const bracketed = new RegExp(`\\b(${names.map((n) => n.replace(' ', '\\s+')).join('|')})(?:\\s+[^\\s(]+){0,3}?\\s+\\([^)]*?${family}(?![a-z])`, 'g');
    const firsts = [...body.matchAll(bracketed)].map((m) => m.index + m[0].length - family.length);
    if (!firsts.includes(first)) out.push(`${rel}: the first ${family} should come in brackets after our name (${names.join(' or ')}), for example "${names[0]} (${open.find((m) => m.name === names[0]).runsOn})".`);
  }
  if (OLD_ID.test(text)) out.push(`${rel}: an old Premium id.`);
  return out;
}

/* ---------------------------------------------------------------- self-tests */

const MUST_CATCH_CODE = [
  ['apps/desktop/src/routes/x.tsx', "  return <p>Parakeet is downloading.</p>;"],
  ['apps/desktop/src-tauri/src/x.rs', '    format!("Downloading Qwen3 1.7B, {pct}%")'],
  ['apps/desktop/src-tauri/src/x.rs', '    "Whisper large-v3-turbo is ready."'],
  ['apps/site/src/sections/x.tsx', "  note: 'The Phonon voices are a 64 MB download.',"],
  ['apps/desktop/src/routes/x.tsx', "  const title = 'Sounder is ready';"],
  ['apps/desktop/src-tauri/src/x.rs', '    "Tiller is downloading. Flow keeps using Helm until it is here."'],
  ['services/cloud/src/x.mjs', `  data: [{ id: 'flow-${'premium'}' }]`],
  ['apps/desktop/src-tauri/src/x.rs', '        name: "Parakeet TDT 0.6B v2",'],
  ['apps/desktop/src-tauri/src/x.rs', '    Phonon => "Phonon voices",'],
  ['apps/desktop/src-tauri/src/x.rs', `    ModelInfo::named("flow-${'premium'}-fast")`],
];
const MUST_PASS_CODE = [
  ['apps/desktop/src/routes/x.tsx', "  const line = 'Runs on Parakeet TDT 0.6B v2, an open model (0.6 billion parameters).';"],
  ['apps/desktop/src-tauri/src/x.rs', '        id: settings::PARAKEET_V2,'],
  ['apps/desktop/src-tauri/src/x.rs', 'pub const QWEN3_4B: &str = "qwen3-4b-instruct-2507";'],
  ['apps/desktop/src-tauri/src/x.rs', '        real: "Parakeet TDT 0.6B v2",'],
  ['apps/desktop/src-tauri/src/x.rs', '    let voices = crate::brand::shown(VOICE_MODEL_ID, "Phonon 31M voices");'],
  ['apps/desktop/src-tauri/src/x.rs', '        credit: "By NVIDIA under CC-BY-4.0, converted to GGUF and quantized by handy-computer.",'],
  ['apps/desktop/src/bridge/x.ts', "  'huggingface.co/unsloth/Qwen3-1.7B-GGUF, pinned revision',"],
  ['apps/desktop/src/routes/x.tsx', '  <span>{NAMES.sounder.name}</span>'],
  ['apps/desktop/src-tauri/src/x.rs', '/// Sounder, Helm and Tiller come from brand.json.'],
  ['apps/desktop/src-tauri/src/x.rs', '    // Phonon runs in its own process.'],
  ['apps/desktop/src-tauri/src/x.rs', 'pub const PHONON_RUNTIME: bool = cfg!(feature = "phonon-tts");'],
  ['apps/desktop/src/routes/x.ts', "  keywords: 'sounder parakeet whisper apple speech download model engine',"],
  ['apps/desktop/src/routes/x.tsx', "  <p>Quiet speech at a whisper is heard.</p>"],
  ['apps/desktop/src-tauri/src/x.rs', '    ModelInfo::named("flow-flagship"),'],
  ['apps/desktop/src-tauri/src/device/deps.rs', '        name: "Parakeet TDT 0.6B v2",'],
  ['apps/desktop/src-tauri/src/x.rs', '    Phonon,'],
  ['apps/desktop/src-tauri/src/x.rs', '        let backend: &dyn Backend = &PhononBackend;'],
  ['crates/flowship-core/src/x.rs', '    Qwen3Small,'],
];
const MUST_CATCH_DOC = [
  ['user', 'Speech runs on Parakeet, an open model. Later, Sounder (Parakeet TDT 0.6B v2).'],
  ['user', 'Flow speaks with the Phonon voices.'],
  ['user', 'Helm is Flow’s model. It runs Qwen3 4B Instruct.'],
  ['user', `Premium lists flow-${'premium'}.`],
  ['technical', '| Parakeet TDT 0.6B v2 | parakeet.gguf |'],
];
const MUST_PASS_DOC = [
  ['user', 'Dictation uses Sounder (Parakeet TDT 0.6B v2). Parakeet runs with Metal.'],
  ['user', 'Flow speaks with Hailer (the Phonon voices), or Hailer again.'],
  ['user', 'The step names Helm or Tiller (the Qwen models) nowhere.'],
  ['user', 'Pick `qwen/qwen3.8-27b` on Groq. Quiet speech at a whisper works. Whispering is another app. Whisper-level speech reads 0.25.'],
  ['user', 'Download it from https://huggingface.co/unsloth/Qwen3-1.7B-GGUF and keep it.'],
  ['technical', '| Parakeet TDT 0.6B v2 (Sounder) | parakeet.gguf |'],
];
const MUST_CATCH_OWNED = [
  'Premium is active. Agent and Flow use Flagship and Clipper, FlowShip\u2019s models, when no key is marked In use.',
  "value: `${models.tiller.name} or ${models.helm.name}, Flow's own models, on your Mac`",
  "'My own language model does not run on Windows yet.'",
  'so I use my smaller model.',
  'Premium gives you our models.',
  "It runs our own model on your Mac.",
];
const MUST_PASS_OWNED = [
  'Premium is active. Agent and Flow use Flagship and Clipper, Premium\u2019s models, when no key is marked In use.',
  "value: `${models.tiller.name} or ${models.helm.name}, open models that run on your Mac`",
  'What a task sends goes through FlowShip\u2019s service and OpenRouter to them.',
  'Code builds with your own key.',
  "Flow's own plans only, not another agent's.",
  'Voice edits need Tiller, Flow\u2019s on-device model, and it is not on this computer yet.',
];
const ROUTE_SCREEN = "export function Plan() {\n  return <p>{PREMIUM_ROUTE}</p>;\n}";
const MUST_CATCH_SCREENS = [
  ['apps/desktop/src/routes/main/x.tsx', "export function X() {\n  return <Button>Get Premium, $12</Button>;\n}"],
  ['apps/site/src/sections/x.tsx', "export function X() {\n  return <p>Premium adds the models.</p>;\n}"],
  ['apps/desktop/src/routes/main/account/account-section.tsx', 'export function Account() {\n  return <p>Account</p>;\n}'],
];
const MUST_PASS_SCREENS = [
  ['apps/desktop/src/routes/main/x.tsx', ROUTE_SCREEN.replace('<p>', '<p>Get Premium. ')],
  ['apps/site/src/sections/x.tsx', 'export function X() {\n  return <p>Premium adds the models. {premiumRoute}</p>;\n}'],
  ['apps/desktop/src/routes/main/x.tsx', "// Premium is mentioned in a comment only\nexport function X() {\n  return plan === 'premium' ? <PremiumLogo /> : null;\n}"],
  ['packages/ui/src/PlanBadge.tsx', "export const PLANS = { premium: { name: 'Premium' } };"],
];
const MUST_CATCH_RUNS_ON = [
  ['x.tsx', 'export function ModelRow({ model }) {\n  return <p>{model.name}</p>;\n}'],
  ['x.tsx', 'export function DeviceChoice({ info }) {\n  const m = info.current.languageModel;\n  return <p>{m.name} is used here</p>;\n}'],
];
const MUST_PASS_RUNS_ON = [
  ['x.tsx', 'export function ModelRow({ model }) {\n  return (<><p>{model.name}</p>{model.runsOn && <p>{model.runsOn}</p>}</>);\n}'],
  ['x.tsx', 'export function modelLine(model) {\n  return `${model.name} is downloading.`;\n}'],
  ['x.tsx', 'export function Choices({ options }) {\n  return options.map((o) => <p>{o.label}</p>);\n}'],
];

const selfErrors = [];
for (const t of MUST_CATCH_OWNED) if (ownershipProblems('x', t).length === 0) selfErrors.push(`self-test: did not catch the claim "${t}"`);
for (const t of MUST_PASS_OWNED) if (ownershipProblems('x', t).length) selfErrors.push(`self-test: wrongly caught "${t}"`);
for (const [rel, t] of MUST_CATCH_SCREENS) if (premiumScreenProblems(rel, t).length === 0) selfErrors.push(`self-test: did not catch a Premium screen without the route: ${rel}`);
for (const [rel, t] of MUST_PASS_SCREENS) if (premiumScreenProblems(rel, t).length) selfErrors.push(`self-test: wrongly caught ${rel}: ${t}`);
for (const [rel, t] of MUST_CATCH_RUNS_ON) if (runsOnProblems(rel, t).length === 0) selfErrors.push(`self-test: did not catch a model name without "Runs on": ${t}`);
for (const [rel, t] of MUST_PASS_RUNS_ON) if (runsOnProblems(rel, t).length) selfErrors.push(`self-test: wrongly caught ${t}`);
for (const [rel, line] of MUST_CATCH_CODE) if (codeLineProblems(rel, line).length === 0) selfErrors.push(`self-test: did not catch ${rel}: ${line.trim()}`);
for (const [rel, line] of MUST_PASS_CODE) {
  const p = codeLineProblems(rel, line);
  if (p.length) selfErrors.push(`self-test: wrongly caught ${p.join('; ')}`);
}
for (const [kind, text] of MUST_CATCH_DOC) if (docProblems('page.md', text, kind === 'technical').length === 0) selfErrors.push(`self-test: did not catch the ${kind} page "${text}"`);
for (const [kind, text] of MUST_PASS_DOC) {
  const p = docProblems('page.md', text, kind === 'technical');
  if (p.length) selfErrors.push(`self-test: wrongly caught the ${kind} page "${text}": ${p.join('; ')}`);
}
if (selfErrors.length) {
  console.error(selfErrors.join('\n'));
  process.exit(1);
}

/* -------------------------------------------------------------- the scan */

const files = execFileSync('git', ['ls-files', '-z', '--cached', '--others', '--exclude-standard'], { cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 })
  .split('\0')
  .filter(Boolean);
const read = (rel) => {
  try {
    const t = readFileSync(join(root, rel), 'utf8');
    return t.includes('\0') ? null : t;
  } catch {
    return null; // removed in the work tree, or not a file
  }
};

for (const rel of PREMIUM_SCREENS.concat(CHOOSE_FILES)) if (!existsSync(join(root, rel))) errors.push(`${rel} is listed in scripts/check-brand.mjs but is not there.`);
const CODE = /^(apps\/desktop\/src|apps\/desktop\/src-tauri\/src|apps\/site\/src|services\/cloud\/src|packages\/ui\/src|crates\/[^/]+\/src|apps\/desktop\/engine)\/.*\.(ts|tsx|rs|mjs|swift)$/;
const TEST = /(\.test\.(ts|tsx|mjs)$|\/tests?\/|(^|\/)tests\.rs$|\/test-utils?\b|\/bench\/)/;
const TECHNICAL = new Set(['docs/architecture.md', 'docs/benchmarks.md', 'docs/decisions.md', 'apps/desktop/engine/BENCHMARK.md']);
// Records and outside sources: kept as written.
const RECORD = /^(docs\/research\/|docs\/flow-upgrade\/(notes\.txt|report\.md|decisions\/|status\.json)|NOTICE$|CHANGELOG\.md$)/;
const PAGE = /(^|\/)README\.md$|^docs\/[^/]+\.md$|^docs\/flow-upgrade\/owner-steps[^/]*\.md$/;

for (const rel of files) {
  if (rel === 'scripts/check-brand.mjs') continue;
  if (CODE.test(rel) && !TEST.test(rel)) {
    const text = read(rel);
    if (text === null) continue;
    const lines = text.split('\n');
    for (let i = 0; i < lines.length; i++) {
      // A Rust file's tests start at its #[cfg(test)] module.
      if (rel.endsWith('.rs') && /^#\[cfg\(test\)\]/.test(lines[i])) break;
      for (const p of codeLineProblems(rel, lines[i])) errors.push(p.replace(`${rel}:`, `${rel}:${i + 1}:`));
      for (const p of ownershipProblems(rel, withoutComments(lines[i]))) errors.push(p.replace(`${rel}:`, `${rel}:${i + 1}:`));
    }
    errors.push(...premiumScreenProblems(rel, text));
    if (CHOOSE_FILES.includes(rel)) errors.push(...runsOnProblems(rel, text));
    continue;
  }
  if (PAGE.test(rel) && !RECORD.test(rel) && !rel.startsWith('node_modules/') && !rel.includes('/node_modules/')) {
    const text = read(rel);
    if (text !== null) errors.push(...docProblems(rel, text, TECHNICAL.has(rel)), ...ownershipProblems(rel, prose(text)));
    continue;
  }
  if (TECHNICAL.has(rel)) {
    const text = read(rel);
    if (text !== null) errors.push(...docProblems(rel, text, true));
    continue;
  }
  // 5. The old ids, in any other file (the owner's notes record the rename).
  if (rel === 'docs/flow-upgrade/notes.txt') continue;
  const text = read(rel);
  if (text !== null && OLD_ID.test(text)) {
    const at = text.split('\n').findIndex((l) => OLD_ID.test(l));
    errors.push(`${rel}:${at + 1}: an old Premium id.`);
  }
}

/* --------------------------------------------- 5. the service's Premium ids */

const { premiumIds } = await import(join(root, 'services/cloud/src/models.mjs'));
const serviceIds = premiumIds();
if (serviceIds?.strong !== models.flagship?.id || serviceIds?.fast !== models.clipper?.id) {
  errors.push(`services/cloud/src/models.mjs: the Premium ids ${JSON.stringify(serviceIds)} are not brand.json's (${models.flagship?.id}, ${models.clipper?.id}).`);
}
for (const rel of files.filter((f) => /^services\/cloud\/src\/.*\.mjs$/.test(f))) {
  const text = read(rel) ?? '';
  for (const m of premium) if (text.includes(`'${m.id}'`) || text.includes(`"${m.id}"`)) errors.push(`${rel}: types the Premium id ${m.id}; read it from models.mjs (premiumNames).`);
}

if (errors.length) {
  console.error(errors.join('\n'));
  console.error(`\n${errors.length} problem(s). Model names live in brand.json ("models"); see the top of scripts/check-brand.mjs.`);
  process.exit(1);
}
console.log(
  `Brand is consistent: ${brand.name} (${brand.bundleId}); ${Object.keys(named).length} model names and the Premium route from brand.json, ` +
    `${MUST_CATCH_CODE.length + MUST_CATCH_DOC.length + MUST_CATCH_OWNED.length + MUST_CATCH_SCREENS.length + MUST_CATCH_RUNS_ON.length} must-catch and ` +
    `${MUST_PASS_CODE.length + MUST_PASS_DOC.length + MUST_PASS_OWNED.length + MUST_PASS_SCREENS.length + MUST_PASS_RUNS_ON.length} must-pass self-tests; ` +
    `the route sentence on ${PREMIUM_SCREENS.length} Premium screens, "Runs on" in ${CHOOSE_FILES.length} files where models are chosen or downloaded.`,
);
