/*
 * The Premium badge right after the greeting that carries the user's name
 * (Home), before the other title markers. Free shows nothing. Owner: builder-paid.
 */
import type { ReactNode } from 'react';
import { PlanBadge } from '@ui/PlanBadge';
import { usePlan } from './use-plan';

export function PlanMark({ show = true, children }: { show?: boolean; children?: ReactNode }) {
  const { view } = usePlan();
  const premium = show && view?.signedIn && view.plan === 'premium';
  if (!premium) return <>{children}</>;
  return (
    <span className="inline-flex items-center gap-2">
      <PlanBadge plan="premium" size="sm" />
      {children}
    </span>
  );
}
