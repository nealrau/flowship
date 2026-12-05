/*
 * The setup downloads in one place (the owner's rule: every dependency is downloaded by the setup, in one pass with one
 * progress view). These tests read the interface's own source for the parts that can start a download, and run the
 * preview's pass for a Mac on Longest battery.
 */
import { describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { deviceMock, idleInstall, type DevicePreference, type InstallPlan } from '@/bridge/areas/device';
import type { ModelInfo, PermissionStatus, Settings } from '@/bridge/types';
import { InstallPassBody } from '../main/install-pass';
import { STEPS, stepAttention, type StepId } from './steps';

const noop = () => undefined;

/** `relative` read from the folder `dir` (both under src): "../main/kit" from "routes/onboarding" is "routes/main/kit". */
function join(dir: string, relative: string): string {
  const parts = dir.split('/').filter(Boolean);
  for (const part of relative.split('/')) {
    if (part === '..') parts.pop();
    else if (part !== '.') parts.push(part);
  }
  return parts.join('/');
}

/** Every source file of the interface, as text, by its path under src (tests left out). Vite names each one from this test's folder. */
const FILES: Record<string, string> = Object.fromEntries(
  Object.entries(import.meta.glob(['../../**/*.ts', '../../**/*.tsx', '!../../**/*.test.ts', '!../../**/*.test.tsx'], { query: '?raw', import: 'default', eager: true }) as Record<string, string>).map(([path, text]) => [
    join('routes/onboarding', path),
    text,
  ]),
);

/** The file an import names, from the file that imports it; null for a package or a file outside src. */
function resolve(from: string, spec: string): string | null {
  let base: string;
  if (spec.startsWith('@/')) base = spec.slice(2);
  else if (spec.startsWith('.')) base = join(from.split('/').slice(0, -1).join('/'), spec);
  else return null;
  return [base, `${base}.ts`, `${base}.tsx`, `${base}/index.ts`, `${base}/index.tsx`].find((candidate) => candidate in FILES) ?? null;
}

/** The interface files the setup is made of: everything the onboarding imports, and what those import, except the bridge (it renders nothing). */
function onboardingFiles(): string[] {
  const seen = new Set<string>();
  const queue = ['routes/onboarding/index.tsx'];
  while (queue.length > 0) {
    const file = queue.pop()!;
    if (seen.has(file) || file.startsWith('bridge/')) continue;
    seen.add(file);
    for (const match of FILES[file]!.matchAll(/(?:import|export)\s[^;]*?from\s+['"]([^'"]+)['"]|import\(\s*['"]([^'"]+)['"]\s*\)/g)) {
      const next = resolve(file, match[1] ?? match[2] ?? '');
      if (next) queue.push(next);
    }
  }
  return [...seen].sort();
}

/** What in a source can start a download: the model list's own call, the pass's start, a choice saved with its download, or a view of the pass. */
const STARTERS: Array<[RegExp, string]> = [
  [/\bmodels\.download\(/g, 'models.download()'],
  [/\.install\.start\(/g, 'install.start()'],
  [/\bdownload:\s*true\b/g, 'download: true'],
  [/<InstallPass(?![A-Za-z])/g, '<InstallPass>'],
  [/<InstallPassBody\b/g, '<InstallPassBody>'],
  [/<InstallOffer\b/g, '<InstallOffer>'],
  [/\buseInstall\(/g, 'useInstall()'],
];

/** The text a person reads in each button of a piece of markup. */
function buttons(html: string): string[] {
  return [...html.matchAll(/<button\b[^>]*>([\s\S]*?)<\/button>/g)].map((m) => m[1]!.replace(/<[^>]*>/g, ' ').replace(/\s+/g, ' ').trim());
}

const granted: PermissionStatus = {
  microphone: 'granted',
  accessibility: 'granted',
  inputMonitoring: 'granted',
  automation: 'granted',
  screenRecording: 'granted',
  contacts: 'not-determined',
  fullDiskAccess: 'not-determined',
  globeKeyAction: 'do-nothing',
};

/** What the model list says on a Mac whose pass fetched the speech model and not the Phonon voices (Longest battery speaks with the Mac voice). */
const batteryModels = [
  { id: 'parakeet-tdt-0.6b-v2', kind: 'speech', name: 'Sounder', source: 'download', sizeBytes: 476_732_896, languages: 'English', license: 'CC-BY-4.0', status: 'ready', recommended: true },
  { id: 'qwen3-1.7b', kind: 'language', name: 'Tiller', source: 'download', sizeBytes: 1_107_409_472, languages: 'English', license: 'Apache-2.0', status: 'ready' },
  { id: 'phonon-31m-en', kind: 'voice', name: 'Hailer', source: 'download', sizeBytes: 66_075_633, languages: 'English', license: 'Apache-2.0', status: 'available' },
] as ModelInfo[];
const batterySettings = { pushKey: 'fn', speechEngine: 'parakeet-tdt-0.6b-v2', agentVoice: 'apple' } as unknown as Settings;

/** Runs the preview's pass to the end on fake timers. */
async function runPass(mock: ReturnType<typeof deviceMock>): Promise<InstallPlan> {
  vi.useFakeTimers();
  try {
    await mock.install.start();
    await vi.advanceTimersByTimeAsync(120_000);
  } finally {
    vi.useRealTimers();
  }
  return mock.install.plan();
}

describe('the setup downloads in one place', () => {
  it('has exactly one element that can start a download, and it is the pass', () => {
    const files = onboardingFiles();
    expect(files).toContain('routes/onboarding/step-device.tsx');
    expect(files).toContain('routes/main/install-pass.tsx');
    // The pass's own module is the pass: what starts a download there is the pass. Everything else the setup is made of may only show it.
    const found = files
      .filter((file) => file !== 'routes/main/install-pass.tsx')
      .flatMap((file) => STARTERS.flatMap(([pattern, what]) => [...FILES[file]!.matchAll(pattern)].map(() => ({ file, what }))));
    expect(found).toEqual([{ file: 'routes/onboarding/step-device.tsx', what: '<InstallPass>' }]);
    // And that view has one button that downloads, with the total on it.
    const plan: InstallPlan = {
      items: [{ id: 'qwen3-1.7b', name: 'Tiller', role: "Flow's on-device model.", origin: 'download', from: 'huggingface.co', sizeBytes: 1_107_409_472, status: 'missing', waits: null }],
      totalBytes: 1_107_409_472,
      freeBytes: null,
      spaceProblem: null,
      notHere: [],
      bundled: [],
    };
    const labels = buttons(renderToStaticMarkup(<InstallPassBody plan={plan} status={idleInstall} device="this Mac" onStart={noop} onCancel={noop} onContinue={noop} laterLabel="Download later" />));
    expect(labels.filter((label) => label.startsWith('Download') && label !== 'Download later')).toEqual(['Download 1.1 GB']);
  });

  it('a Mac on Longest battery finishes the setup with nothing marked "needs attention" and no Phonon asked for', async () => {
    const mock = deviceMock(noop, []);
    await mock.setPreference('battery', { download: false });
    const before = await mock.install.plan();
    expect(before.items.map((i) => i.id)).not.toContain('phonon-31m-en');
    expect(before.totalBytes).toBeGreaterThan(0);
    const after = await runPass(mock);
    expect(after.totalBytes).toBe(0);
    const marks = stepAttention({ permissions: granted, settings: batterySettings, models: batteryModels, plan: after, platform: 'macos' });
    expect(Object.entries(marks).filter(([, ok]) => ok === false)).toEqual([]);
  });

  it('marks the This Mac step "needs attention" exactly while the pass has something left to fetch', async () => {
    const mock = deviceMock(noop, []);
    await mock.setPreference('balanced', { download: false });
    const missing = await mock.install.plan();
    const marks = (plan: InstallPlan | null) => stepAttention({ permissions: granted, settings: batterySettings, models: batteryModels, plan, platform: 'macos' }).device;
    expect(marks(missing)).toBe(false);
    expect(marks(await runPass(mock))).toBe(true);
    expect(marks(null)).toBeNull();
  });

  it('runs the pass after every choice of the setup, and the pass lists what was chosen', async () => {
    // No step after This Mac holds a download of its own: the speech and voice step is gone, its downloads are the pass's.
    expect(STEPS as readonly string[]).not.toContain('models');
    const device = STEPS.indexOf('device' as StepId);
    expect(device).toBeGreaterThan(STEPS.indexOf('key'));
    for (const preference of ['quality', 'balanced', 'battery'] as DevicePreference[]) {
      const mock = deviceMock(noop, []);
      const change = await mock.setPreference(preference, { download: false });
      const chosen = change.info.current;
      const plan = await mock.install.plan();
      const want = [chosen.speechModel.id, 'silero-vad-v6.2', chosen.languageModel.id, ...(chosen.voice === 'phonon' ? ['phonon-31m-en'] : [])];
      expect(plan.items.map((i) => i.id)).toEqual(want);
      expect(plan.totalBytes).toBe(plan.items.reduce((sum, i) => sum + i.sizeBytes, 0));
    }
  });
});
