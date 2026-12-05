/*
 * Where Premium's models come from, in one sentence (decision L51). The app
 * and the site pass the "models" block of brand.json; this file holds only
 * the wording, so every screen that offers or shows Premium says the same
 * thing: every real model, its maker, and every way a task's request can go.
 */

/** One real model a Premium tier can run on. */
export interface RealModel {
  /** The real model, as its maker writes it ("Claude Sonnet 5.5"). */
  runsOn: string;
  maker: string;
}

export interface PremiumModelNames {
  name: string;
  /** Every real model it can run on, in words ("Claude Sonnet 5.5 or GPT-6.2 Sol"). */
  runsOn: string;
  maker: string;
  /** Each real model it can run on, with its maker. */
  realModels: RealModel[];
}

export interface RouteStop {
  company: string;
  /** How the stop is named in a sentence, when not the company's name alone ("FlowShip's service"). */
  what?: string;
  host?: string;
}

/** One way a request can go: from FlowShip's service, through each company in between, to the models' maker. */
export interface RoutePath {
  provider: string;
  route: RouteStop[];
}

export interface PremiumNames {
  flagship: PremiumModelNames;
  clipper: PremiumModelNames;
  premiumRoute: { routes: RoutePath[] };
}

const or = (items: string[]) => (items.length <= 2 ? items.join(' or ') : `${items.slice(0, -1).join(', ')} or ${items.at(-1)}`);

/** "Claude Sonnet 5.5 and Claude Haiku 5.5 from Anthropic, or GPT-6.2 Sol and GPT-6 Luna from OpenAI" */
export function premiumModelsFrom({ flagship: f, clipper: c }: PremiumNames): string {
  const makers = [...new Set([...f.realModels, ...c.realModels].map((m) => m.maker))];
  const parts = makers.map((maker) => {
    const own = [f, c].map((t) => t.realModels.find((m) => m.maker === maker)?.runsOn).filter((x): x is string => Boolean(x));
    return `${own.join(' and ')} from ${maker}`;
  });
  return parts.join(', or ');
}

/** "Clipper runs on Claude Haiku 5.5 from Anthropic or GPT-6 Luna from OpenAI." */
export function premiumRunsOnLine(m: PremiumModelNames): string {
  return `${m.name} runs on ${or(m.realModels.map((r) => `${r.runsOn} from ${r.maker}`))}.`;
}

/**
 * Every way a request can go, in words: "through FlowShip's service to Anthropic (directly or through
 * OpenRouter) or to OpenAI". Routes to the same maker are said once.
 */
export function premiumRouteWords({ premiumRoute }: PremiumNames): string {
  const first = premiumRoute.routes[0]?.route[0];
  const start = first ? (first.what ?? first.company) : "FlowShip's service";
  const makers = new Map<string, string[]>();
  for (const { route } of premiumRoute.routes) {
    const maker = route.at(-1)!.company;
    const between = route.slice(1, -1).map((s) => s.what ?? s.company).join(' and ');
    makers.set(maker, [...(makers.get(maker) ?? []), between]);
  }
  // One maker, always through the same companies: "through FlowShip's service and OpenRouter to Anthropic".
  const only = [...makers];
  if (only.length === 1 && only[0]![1].every(Boolean)) return `through ${start} and ${or(only[0]![1])} to ${only[0]![0]}`;
  const ways = [...makers].map(([maker, between]) => {
    const through = between.filter(Boolean);
    if (!through.length) return `to ${maker}`;
    if (through.length === between.length) return `through ${or(through)} to ${maker}`;
    return `to ${maker} (directly or through ${or(through)})`;
  });
  return `through ${start} ${ways.join(' or ')}`;
}

/**
 * "Premium runs on Claude Sonnet 5.5 and Claude Haiku 5.5 from Anthropic, or GPT-6.2 Sol and GPT-6 Luna from
 * OpenAI. What a task sends goes through FlowShip's service to Anthropic (directly or through OpenRouter) or to
 * OpenAI."
 */
export function premiumRouteSentence(names: PremiumNames): string {
  return `Premium runs on ${premiumModelsFrom(names)}. What a task sends goes ${premiumRouteWords(names)}.`;
}
