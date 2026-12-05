// Idea 17 (decision L42): every model a person sees carries FlowShip's name
// from brand.json, with the real open model it runs on under it, and the
// credits still name every open model with its licence.
import { describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import brandJson from '../../../../../brand.json';
import { MODELS, PREMIUM, PREMIUM_NAMES, PREMIUM_ROUTE, PREMIUM_ROUTE_WORDS, localModel, premiumRunsOn, runsOnLine, shownName, withReal } from '@/lib/model-names';
import { premiumRouteSentence } from '@ui/lib/premium-route';
import { PLANS } from '@ui/PlanBadge';
import { mockDataMap } from '@/bridge/areas/privacy';
import { premiumRoute as sitePremiumRoute } from '../../../../site/src/brand';
import { mockBridge } from '@/bridge/mock';
import { deviceMock, idleInstall, type InstallPlan } from '@/bridge/areas/device';
import { ModelTitle, creditLine } from './settings-sections';
import { InstallPassBody } from './install-pass';

vi.mock('@tauri-apps/api/core', () => ({ invoke: async () => undefined }));

/** The text a person reads: tags removed, the escaped apostrophe, quote and ampersand turned back. */
function textOf(html: string): string {
  return html.replace(/<[^>]*>/g, ' ').replace(/&#x27;/g, "'").replace(/&quot;/g, '"').replace(/&amp;/g, '&').replace(/\s+/g, ' ').trim();
}

// The open models run on this device (an id here); Premium's models have a real model too since L51, on another company's servers.
const OPEN = Object.values(MODELS).filter((m) => m.local);

describe('17.1: brand.json holds every model name once', () => {
  it('the names, the real models and the Premium ids are the ones L42 chose', () => {
    const { premiumRoute, ...named } = brandJson.models;
    expect(MODELS).toEqual(named);
    expect(premiumRoute.routes.map((r) => r.route.map((s) => s.company))).toEqual([
      ['FlowShip', 'Anthropic'],
      ['FlowShip', 'OpenRouter', 'Anthropic'],
      ['FlowShip', 'OpenAI'],
    ]);
    expect(Object.fromEntries(OPEN.map((m) => [m.name, m.runsOn]))).toEqual({
      Sounder: 'Parakeet TDT 0.6B v2',
      'Sounder Europe': 'Parakeet TDT 0.6B v3',
      'Sounder World': 'Whisper large-v3-turbo',
      Helm: 'Qwen3 4B Instruct',
      Tiller: 'Qwen3 1.7B',
      Hailer: 'Phonon 31M voices',
    });
    expect([PREMIUM.strong.name, PREMIUM.strong.id, PREMIUM.fast.name, PREMIUM.fast.id]).toEqual(['Flagship', 'flow-flagship', 'Clipper', 'flow-clipper']);
    expect(new Set(Object.values(MODELS).map((m) => m.name)).size).toBe(Object.keys(MODELS).length);
  });

  it('a model brand.json does not name keeps the name it was given', () => {
    expect(shownName('claude-opus-5-5', 'Claude Opus 5.5')).toBe('Claude Opus 5.5');
    expect(runsOnLine('claude-opus-5-5')).toBeUndefined();
    expect(withReal('parakeet-tdt-0.6b-v2', 'x')).toBe('Sounder (Parakeet TDT 0.6B v2)');
  });
});

describe('17.2: the app shows our names, with the "Runs on" line', () => {
  it('the Settings model list: our name as the title and, under it, the real model and its size', async () => {
    const list = await mockBridge.models.list();
    for (const m of list) {
      const named = localModel(m.id);
      expect(named, m.id).toBeDefined();
      const text = textOf(renderToStaticMarkup(<ModelTitle model={m} />));
      expect(text).toBe(`${named!.name} Runs on ${named!.runsOn}, an open model (${named!.size}).`);
    }
    expect(list.map((m) => m.name)).toEqual(['Sounder', 'Sounder Europe', 'Sounder World', 'Helm', 'Hailer']);
  });

  it('the download pass: each item by our name, the real model under it', () => {
    const plan: InstallPlan = {
      items: [
        { id: 'parakeet-tdt-0.6b-v2', name: shownName('parakeet-tdt-0.6b-v2', 'x'), runsOn: runsOnLine('parakeet-tdt-0.6b-v2'), role: 'Hears dictation in English.', origin: 'download', from: 'huggingface.co', sizeBytes: 475_491_840, status: 'missing', waits: 'Dictation waits for it.' },
        { id: 'qwen3-1.7b', name: shownName('qwen3-1.7b', 'x'), runsOn: runsOnLine('qwen3-1.7b'), role: "Flow's on-device model.", origin: 'download', from: 'huggingface.co', sizeBytes: 1_107_409_472, status: 'missing', waits: 'Voice edits wait for it.' },
      ],
      totalBytes: 1_582_901_312,
      freeBytes: 120_000_000_000,
      spaceProblem: null,
      notHere: [],
      bundled: [],
    };
    const text = textOf(renderToStaticMarkup(<InstallPassBody plan={plan} status={idleInstall} device="this Mac" onStart={() => undefined} onCancel={() => undefined} laterLabel="Download later" />));
    expect(text).toContain('Sounder');
    expect(text).toContain('Runs on Parakeet TDT 0.6B v2, an open model (0.6 billion parameters).');
    expect(text).toContain('Tiller');
    expect(text).toContain('Runs on Qwen3 1.7B, an open model (1.7 billion parameters).');
    expect(text.indexOf('Sounder')).toBeLessThan(text.indexOf('Runs on Parakeet'));
  });

  it('the mock bridge names the download pass and the device the same way', async () => {
    const device = deviceMock(() => undefined);
    const plan = await device.install.plan();
    const named = plan.items.filter((i) => localModel(i.id));
    expect(named.length).toBeGreaterThan(0);
    for (const item of named) {
      expect(item.name).toBe(localModel(item.id)!.name);
      expect(item.runsOn).toBe(runsOnLine(item.id));
    }
    const info = await device.info();
    for (const m of [info.current.speechModel, info.current.languageModel].filter((x) => x && localModel(x.id))) {
      expect(m!.name).toBe(localModel(m!.id)!.name);
      expect(m!.runsOn).toBe(runsOnLine(m!.id));
    }
  });
});

describe('17.4: the credits still name every open model and its licence', () => {
  it('each open model: the real name first, our name beside it, then the licence', async () => {
    const list = await mockBridge.models.list();
    const licences: Record<string, string> = { Sounder: 'CC-BY-4.0', 'Sounder Europe': 'CC-BY-4.0', 'Sounder World': 'MIT', Helm: 'Apache-2.0', Hailer: 'Apache-2.0' };
    for (const m of list) {
      const real = localModel(m.id)!.runsOn!;
      expect(creditLine(m)).toBe(`${real} (${m.name}): ${licences[m.name]}.`);
    }
    // Tiller is listed by the app only once its file is here; its line has the same shape.
    expect(creditLine({ id: MODELS.tiller.local!, name: MODELS.tiller.name, license: 'Apache-2.0' })).toBe('Qwen3 1.7B (Tiller): Apache-2.0.');
    // Every open model of brand.json is credited by one of these.
    const credited = [...list.map((m) => creditLine(m)), creditLine({ id: MODELS.tiller.local!, name: MODELS.tiller.name, license: 'Apache-2.0' })];
    for (const m of OPEN) expect(credited.some((c) => c.startsWith(`${m.runsOn} (${m.name})`)), m.name).toBe(true);
  });
});

describe('L51: wherever Premium is offered or shown, it says whose models it runs and every company on the way', () => {
  it('one sentence from brand.json, the same in the app and on the site', () => {
    expect(PREMIUM_ROUTE).toBe(
      "Premium runs on Claude Sonnet 5.5 and Claude Haiku 5.5 from Anthropic, or GPT-6.2 Sol and GPT-6 Luna from OpenAI. What a task sends goes through FlowShip's service to Anthropic (directly or through OpenRouter) or to OpenAI.",
    );
    expect(sitePremiumRoute).toBe(PREMIUM_ROUTE);
    expect(PREMIUM_ROUTE_WORDS).toBe("through FlowShip's service to Anthropic (directly or through OpenRouter) or to OpenAI");
    // Every company on every route is named, and every real model with its maker.
    for (const { route } of brandJson.models.premiumRoute.routes) for (const stop of route) expect(PREMIUM_ROUTE_WORDS).toContain(stop.company);
    for (const m of [...PREMIUM.strong.realModels!, ...PREMIUM.fast.realModels!]) expect(PREMIUM_ROUTE).toContain(m.runsOn);
    expect([PREMIUM.strong.realModels!.map((m) => m.maker), PREMIUM.fast.realModels!.map((m) => m.maker)]).toEqual([
      ['Anthropic', 'OpenAI'],
      ['Anthropic', 'OpenAI'],
    ]);
  });

  it('the wording follows the route: other makers, and a route with no company in between', () => {
    const start = PREMIUM_NAMES.premiumRoute.routes[0]!.route[0]!;
    const other = { ...PREMIUM_NAMES, clipper: { ...PREMIUM_NAMES.clipper, realModels: [{ runsOn: 'Gemini 3.8 Flash', maker: 'Google' }] } };
    expect(premiumRouteSentence(other)).toContain('Claude Sonnet 5.5 from Anthropic, or GPT-6.2 Sol from OpenAI, or Gemini 3.8 Flash from Google');
    const direct = { ...PREMIUM_NAMES, premiumRoute: { routes: [{ provider: 'anthropic', route: [start, { company: 'Anthropic' }] }] } };
    expect(premiumRouteSentence(direct)).toContain("goes through FlowShip's service to Anthropic.");
    const through = { ...PREMIUM_NAMES, premiumRoute: { routes: [{ provider: 'openrouter', route: [start, { company: 'OpenRouter' }, { company: 'Anthropic' }] }] } };
    expect(premiumRouteSentence(through)).toContain("goes through FlowShip's service and OpenRouter to Anthropic.");
  });

  it('the pace line keeps its words; the detail adds the real model', () => {
    expect(premiumRunsOn(PREMIUM.fast)).toBe('Clipper runs on Claude Haiku 5.5 from Anthropic or GPT-6 Luna from OpenAI.');
    expect(premiumRunsOn(PREMIUM.strong)).toBe('Flagship runs on Claude Sonnet 5.5 from Anthropic or GPT-6.2 Sol from OpenAI.');
  });

  it('the Premium card keeps its three short lines: the sentence is not one of them', () => {
    expect(PLANS.premium.points.length).toBeLessThanOrEqual(3);
    for (const line of PLANS.premium.points) expect(line).not.toContain('Anthropic');
  });

  it('the data map says where a task goes on Premium', () => {
    for (const id of ['screen', 'front']) expect(mockDataMap().find((s) => s.id === id)!.note).toContain(`on Premium ${PREMIUM_ROUTE_WORDS}`);
  });
});
