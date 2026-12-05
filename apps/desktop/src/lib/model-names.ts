/*
 * FlowShip's names for the models it runs (decision L42), from brand.json's
 * "models" block, the one place they are written. Each open model is shown
 * with our name and, under it, the real model it runs on, so the person always
 * knows what runs. Provider models chosen for the person's own key keep their
 * own names (they are other companies' names).
 */
import brandJson from '../../../../brand.json';
import { premiumRouteSentence, premiumRouteWords, premiumRunsOnLine, type PremiumNames, type RealModel } from '@ui/lib/premium-route';

export interface ModelName {
  /** Our name, such as "Sounder". */
  name: string;
  /** The real model it runs on, such as "Parakeet TDT 0.6B v2", or for Premium every one ("Claude Sonnet 5.5 or GPT-6.2 Sol"). */
  runsOn?: string;
  /** Who made the real model ("NVIDIA", "Anthropic"). None of them is FlowShip. */
  maker?: string;
  /** For Premium: each real model it can run on, its maker, and the id each provider is asked for. */
  realModels?: (RealModel & { upstream: Partial<Record<string, string>> })[];
  /** Its size in words, such as "0.6 billion parameters". */
  size?: string;
  /** The model's id on this device. */
  local?: string;
  /** The id the Premium service lists. */
  id?: string;
  /** What it is for, in a few words. */
  for: string;
}

const { premiumRoute, ...named } = brandJson.models;

export type ModelKey = keyof typeof named;

export const MODELS: Record<ModelKey, ModelName> = named;

/** A model by its key in brand.json. */
export function model(key: ModelKey): ModelName {
  return MODELS[key];
}

/** The model this device runs under this id, if brand.json names it. */
export function localModel(id: string): ModelName | undefined {
  return Object.values(MODELS).find((m) => m.local !== undefined && m.local === id);
}

/** Our name for a model on this device, or `fallback` for anything brand.json does not name. */
export function shownName(id: string, fallback: string): string {
  return localModel(id)?.name ?? fallback;
}

/** "Runs on Parakeet TDT 0.6B v2, an open model (0.6 billion parameters)." */
export function runsOnLine(id: string): string | undefined {
  const m = localModel(id);
  if (!m?.runsOn) return undefined;
  return m.size ? `Runs on ${m.runsOn}, an open model (${m.size}).` : `Runs on ${m.runsOn}, an open model.`;
}

/** Our name with the real one in brackets: "Sounder (Parakeet TDT 0.6B v2)". */
export function withReal(id: string, fallback: string): string {
  const m = localModel(id);
  if (!m) return fallback;
  return m.runsOn ? `${m.name} (${m.runsOn})` : m.name;
}

/** The two Premium models: Flagship (strong) and Clipper (fast). */
export const PREMIUM = { strong: MODELS.flagship, fast: MODELS.clipper } as const;

/** Premium's names and the companies its requests pass through, as the shared wording takes them. */
export const PREMIUM_NAMES: PremiumNames = { flagship: named.flagship, clipper: named.clipper, premiumRoute };

/**
 * Said wherever Premium is offered or shown as active (L51): "Premium runs on Claude Sonnet 5.5 and Claude Haiku 5.5
 * from Anthropic, or GPT-6.2 Sol and GPT-6 Luna from OpenAI. What a task sends goes through FlowShip's service to
 * Anthropic (directly or through OpenRouter) or to OpenAI."
 */
export const PREMIUM_ROUTE = premiumRouteSentence(PREMIUM_NAMES);

/** Where a Premium request goes: "through FlowShip's service to Anthropic (directly or through OpenRouter) or to OpenAI" (every company on every route). */
export const PREMIUM_ROUTE_WORDS = premiumRouteWords(PREMIUM_NAMES);

/** "Clipper runs on Claude Haiku 5.5 from Anthropic or GPT-6 Luna from OpenAI." */
export function premiumRunsOn(m: ModelName): string {
  return premiumRunsOnLine({ name: m.name, runsOn: m.runsOn ?? '', maker: m.maker ?? '', realModels: m.realModels ?? [] });
}
