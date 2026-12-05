// Check 8.6: Premium shows next to the user name in a rectangle with rainbow
// text; Free shows no badge. Readable in light and dark, still under reduced motion.
//   pnpm --filter @flowship/desktop test -- plan
import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { PLAN_BADGE_COLORS, PLAN_BADGE_CSS, PLAN_BADGE_FILL, PlanBadge } from '@ui/PlanBadge';
import { NameWithPlan } from './name-with-plan';
import { planMock, type AccountView } from '@/bridge/areas/plan';
import { AccountPlanLogo, SidebarLogoFor } from './plan-logo';
import { PremiumCardLogo } from '@site/sections/pricing';

/** WCAG relative luminance and contrast ratio. */
function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * (r ?? 0) + 0.7152 * (g ?? 0) + 0.0722 * (b ?? 0);
}
const contrast = (a: string, b: string) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
};

describe('plan badge', () => {
  it('shows Premium as a pixel rectangle with rainbow letters', () => {
    const html = renderToStaticMarkup(<PlanBadge plan="premium" />);
    expect(html).toContain('class="plan-badge"');
    expect(html).toContain('aria-label="Premium plan"');
    const letters = [...html.matchAll(/<span class="plan-badge-letter" style="color:(#[0-9a-f]{6})[^"]*">([A-Z])<\/span>/g)];
    expect(letters.map((m) => m[2]).join('')).toBe('PREMIUM');
    expect(letters.map((m) => m[1])).toEqual([...PLAN_BADGE_COLORS]);
    expect(new Set(letters.map((m) => m[1])).size).toBe(7);
    // The rectangle: a ring and a fill with stepped one-pixel corners.
    expect(PLAN_BADGE_CSS).toContain('.plan-badge::before');
    expect(PLAN_BADGE_CSS).toContain(`background:${PLAN_BADGE_FILL}`);
    expect(PLAN_BADGE_CSS).toContain('clip-path:polygon(1px 0');
  });

  it('shows nothing for Free or an unknown plan', () => {
    expect(renderToStaticMarkup(<PlanBadge plan="free" />)).toBe('');
    expect(renderToStaticMarkup(<PlanBadge plan={null} />)).toBe('');
    expect(renderToStaticMarkup(<PlanBadge plan={undefined} />)).toBe('');
  });

  it('sits right after the user name for Premium, and Free shows the name alone', () => {
    const premium = renderToStaticMarkup(<NameWithPlan name="Sam" plan="premium" />);
    expect(premium.indexOf('Sam')).toBeGreaterThan(-1);
    expect(premium.indexOf('Sam')).toBeLessThan(premium.indexOf('plan-badge'));
    const free = renderToStaticMarkup(<NameWithPlan name="Sam" plan="free" />);
    expect(free).toContain('Sam');
    expect(free).not.toContain('plan-badge');
  });

  it('keeps every letter readable in light and dark themes', () => {
    // The fill is the same dark color in both themes, so one check covers both.
    for (const color of PLAN_BADGE_COLORS) expect(contrast(color, PLAN_BADGE_FILL)).toBeGreaterThanOrEqual(4.5);
    // The ring follows the ink color, so the badge stands apart from light paper (dark fill) and dark paper (light ring).
    expect(contrast(PLAN_BADGE_FILL, '#f5f0e6')).toBeGreaterThanOrEqual(3);
    expect(contrast('#f2eadb', '#171512')).toBeGreaterThanOrEqual(3);
  });

  it('stops the color cycle under reduced motion and the Motion switch', () => {
    expect(PLAN_BADGE_CSS).toContain('@media (prefers-reduced-motion: reduce){.plan-badge-letter{animation:none}}');
    expect(PLAN_BADGE_CSS).toContain(':root[data-motion="off"] .plan-badge-letter{animation:none}');
    // Without the animation each letter keeps its own static color (set inline).
    expect(renderToStaticMarkup(<PlanBadge plan="premium" />)).toContain('style="color:#ff6b6b');
  });
});

describe('plan bridge mock', () => {
  it('goes from Free to Premium and back, and checkout needs an account', async () => {
    const events: AccountView[] = [];
    const plan = planMock((_event, payload) => events.push(payload));
    expect((await plan.status()).plan).toBe('free');
    await expect(plan.checkout()).rejects.toThrow(/Sign in/);
    const signedIn = await plan.signIn();
    expect(signedIn.signedIn).toBe(true);
    expect(signedIn.accountId).toMatch(/^acct_[0-9a-f]{32}$/);
    await plan.checkout();
    expect((await plan.status()).plan).toBe('premium');
    expect(events.at(-1)?.plan).toBe('premium');
    await plan.manage();
    expect((await plan.status()).plan).toBe('free');
    expect((await plan.signOut()).signedIn).toBe(false);
  });
});

/** Every element with role="img" and its accessible name, from static markup. */
const images = (html: string) => [...html.matchAll(/<[^>]*role="img"[^>]*aria-label="([^"]*)"[^>]*>/g)].map((m) => m[1]);
const variants = (html: string) => [...html.matchAll(/data-premium-logo="([ABC])"/g)].map((m) => m[1]);

describe('premium logo', () => {
  it('the sidebar shows FLOWSHIP PREMIUM (variant B) for Premium only', () => {
    const premium = renderToStaticMarkup(<SidebarLogoFor plan="premium" />);
    expect(images(premium)).toContain('FlowShip Premium');
    expect(variants(premium)).toEqual(['B']);
    for (const plan of ['free', null, undefined] as const) {
      const free = renderToStaticMarkup(<SidebarLogoFor plan={plan} />);
      expect(images(free)).not.toContain('FlowShip Premium');
      expect(variants(free)).toEqual([]);
    }
  });

  it('the Account screen shows variant A on the Premium plan only', () => {
    const premium = renderToStaticMarkup(<AccountPlanLogo plan="premium" />);
    expect(images(premium)).toEqual(['FlowShip Premium']);
    expect(variants(premium)).toEqual(['A']);
    expect(renderToStaticMarkup(<AccountPlanLogo plan="free" />)).toBe('');
  });

  it('the site Premium card renders variant A (and B where the card is too narrow for A)', () => {
    const html = renderToStaticMarkup(<PremiumCardLogo />);
    expect(variants(html)).toEqual(['A', 'B']);
    expect(images(html).every((n) => n === 'FlowShip Premium')).toBe(true);
    expect(html).toMatch(/class="hidden lg:inline-block"><span[^>]*data-premium-logo="A"/);
  });
});
