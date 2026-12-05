/*
 * The Premium logo in the app (idea 8). Owner: builder-paid.
 * A Premium member sees FLOWSHIP PREMIUM where the FlowShip logo is (variant B
 * in the sidebar, variant A on the Account screen); a Free user keeps the
 * normal logo, unchanged. See docs/design/premium-logo.md.
 */
import { LogoBadge } from '@art/LogoBadge.tsx';
import { PremiumLogo } from '@art/PremiumLogo.tsx';
import type { PlanTierName } from '@ui/PlanBadge';
import { usePlan } from './use-plan';

/** The sidebar logo for a plan: B for Premium, the normal badge otherwise. */
export function SidebarLogoFor({ plan }: { plan: PlanTierName | null | undefined }) {
  return plan === 'premium' ? <PremiumLogo variant="B" size="md" /> : <LogoBadge size="md" />;
}

/** The sidebar logo, following the account's plan. */
export function SidebarLogo() {
  const { view } = usePlan();
  return <SidebarLogoFor plan={view?.signedIn ? view.plan : 'free'} />;
}

/** The Account screen's logo: variant A on the Premium plan, nothing on Free. */
export function AccountPlanLogo({ plan }: { plan: PlanTierName | null | undefined }) {
  return plan === 'premium' ? <PremiumLogo variant="A" size="md" /> : null;
}
