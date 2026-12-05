/*
 * PlanBadge: the Premium mark shown next to the user's name (idea 8). Owner: builder-paid.
 *
 * A pixel rectangle (stepped 1 px corners, like .px-frame) with the word
 * PREMIUM in rainbow letters. The rectangle is always dark, with a ring in
 * the ink color, so the letters keep the same contrast in light and dark
 * themes (each letter is at least 4.5:1 against the fill). The colors step
 * along the word every 400 ms; with reduced motion (the system setting or
 * the site's Motion switch) the letters stay still. Free shows nothing.
 */
import type { CSSProperties } from 'react';

export type PlanTierName = 'free' | 'premium';

/** The fill behind the letters, in both themes. */
export const PLAN_BADGE_FILL = '#16130f';

/** One color per letter of PREMIUM, red to pink. Each is 4.5:1 or more on the fill. */
export const PLAN_BADGE_COLORS = ['#ff6b6b', '#ffa94d', '#ffe066', '#69db7c', '#4dabf7', '#9d85ff', '#f783ac'] as const;

const WORD = 'PREMIUM';
const STEP_MS = 400;

/** The badge's stylesheet: the stepped frame and the letter cycle, off under reduced motion. */
export const PLAN_BADGE_CSS = [
  `.plan-badge{position:relative;isolation:isolate;display:inline-flex;align-items:center;vertical-align:middle;white-space:nowrap;font-family:var(--font-pixel,ui-monospace,monospace);letter-spacing:0.04em;line-height:1;color:${PLAN_BADGE_COLORS[0]}}`,
  // Ring (ink) then fill, both with stepped corners.
  `.plan-badge::before,.plan-badge::after{content:"";position:absolute;pointer-events:none;clip-path:polygon(1px 0,calc(100% - 1px) 0,calc(100% - 1px) 1px,100% 1px,100% calc(100% - 1px),calc(100% - 1px) calc(100% - 1px),calc(100% - 1px) 100%,1px 100%,1px calc(100% - 1px),0 calc(100% - 1px),0 1px,1px 1px)}`,
  '.plan-badge::before{inset:0;z-index:-2;background:var(--ink,#1d1a16)}',
  `.plan-badge::after{inset:1px;z-index:-1;background:${PLAN_BADGE_FILL}}`,
  '.plan-badge[data-size="sm"]{height:22px;padding:0 6px;font-size:16px}',
  '.plan-badge[data-size="md"]{height:24px;padding:0 8px;font-size:16px}',
  `@keyframes plan-badge-cycle{${PLAN_BADGE_COLORS.map((c, i) => `${((i * 100) / PLAN_BADGE_COLORS.length).toFixed(3)}%{color:${c}}`).join('')}}`,
  `.plan-badge-letter{animation:plan-badge-cycle ${STEP_MS * PLAN_BADGE_COLORS.length}ms step-end infinite}`,
  '@media (prefers-reduced-motion: reduce){.plan-badge-letter{animation:none}}',
  ':root[data-motion="off"] .plan-badge-letter{animation:none}',
].join('\n');

/** Adds the badge's stylesheet to <head>, once. Safe to call anywhere. */
export function ensurePlanBadgeStyles(): void {
  if (typeof document === 'undefined') return;
  let el = document.getElementById('flowship-plan-badge');
  if (!el) {
    el = document.createElement('style');
    el.id = 'flowship-plan-badge';
    document.head.append(el);
  }
  if (el.textContent !== PLAN_BADGE_CSS) el.textContent = PLAN_BADGE_CSS;
}

ensurePlanBadgeStyles();

/**
 * The two plans in plain words, shared by the app's Account screen and the
 * site (docs/pricing.md). At most three short lines a card (copy.test.mjs):
 * Free has every feature; Premium adds models, not features. How pacing
 * works lives below the cards on the site and in docs/pricing.md.
 */
export const PLANS = {
  free: {
    name: 'Free',
    price: 'Free',
    points: ['Everything in FlowShip: dictation, Flow, Agent, Code, Ghost mode.', 'Your own key for cloud models.', 'No account needed.'],
  },
  premium: {
    name: 'Premium',
    price: '$12 a month',
    points: ['Everything in Free.', 'No key needed: FlowShip provides the models for Agent and Flow.', 'Unlimited, paced after heavy use.'],
  },
} as const;

export interface PlanBadgeProps {
  plan: PlanTierName | null | undefined;
  size?: 'sm' | 'md';
  className?: string;
}

/** The Premium badge. Renders nothing for Free (or before the plan is known). */
export function PlanBadge({ plan, size = 'md', className }: PlanBadgeProps) {
  if (plan !== 'premium') return null;
  return (
    <span className={className ? `plan-badge ${className}` : 'plan-badge'} data-size={size} data-plan="premium" title="Premium plan" role="img" aria-label="Premium plan">
      <span aria-hidden="true">
        {[...WORD].map((letter, i) => (
          <span
            key={i}
            className="plan-badge-letter"
            // Static color for reduced motion; the animation starts each letter at its own step so the rainbow moves along the word.
            style={{ color: PLAN_BADGE_COLORS[i % PLAN_BADGE_COLORS.length], animationDelay: `${-i * STEP_MS}ms` } as CSSProperties}
          >
            {letter}
          </span>
        ))}
      </span>
    </span>
  );
}
