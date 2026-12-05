/*
 * Where Premium's models come from, in one sentence (decision L51). The app
 * and the site pass the "models" block of brand.json; this file holds only
 * the wording, so every screen that offers or shows Premium says the same
 * thing: the real models, their maker, and every company a task's request
 * passes through on the way.
 */

export interface PremiumModelNames {
  name: string;
  /** The real model, as its maker writes it ("Claude Sonnet 5.5"). */
  runsOn: string;
  maker: string;
}

export interface RouteStop {
  company: string;
  /** How the stop is named in a sentence, when not the company's name alone ("FlowShip's service"). */
  what?: string;
  host?: string;
}

export interface PremiumNames {
  flagship: PremiumModelNames;
  clipper: PremiumModelNames;
  premiumRoute: { route: RouteStop[] };
}

/** "Claude Sonnet 5.5 and Claude Haiku 5.5 from Anthropic" */
export function premiumModelsFrom({ flagship: f, clipper: c }: PremiumNames): string {
  return f.maker === c.maker ? `${f.runsOn} and ${c.runsOn} from ${f.maker}` : `${f.runsOn} from ${f.maker} and ${c.runsOn} from ${c.maker}`;
}

/** Every stop before the models' maker: "FlowShip's service and OpenRouter". */
export function premiumThrough({ premiumRoute }: PremiumNames): string {
  const stops = premiumRoute.route.slice(0, -1).map((s) => s.what ?? s.company);
  return stops.length <= 2 ? stops.join(' and ') : `${stops.slice(0, -1).join(', ')} and ${stops.at(-1)}`;
}

/**
 * "Premium runs on Claude Sonnet 5.5 and Claude Haiku 5.5 from Anthropic. What a
 * task sends goes through FlowShip's service and OpenRouter to them."
 */
export function premiumRouteSentence(names: PremiumNames): string {
  return `Premium runs on ${premiumModelsFrom(names)}. What a task sends goes through ${premiumThrough(names)} to them.`;
}
