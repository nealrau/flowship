/*
 * The user's name with the Premium badge after it (idea 8). Free shows the
 * name alone. Owner: builder-paid.
 */
import { PlanBadge, type PlanTierName } from '@ui/PlanBadge';

export function NameWithPlan({ name, plan }: { name: string; plan: PlanTierName | null | undefined }) {
  return (
    <span className="inline-flex flex-wrap items-center gap-2">
      {name && <span>{name}</span>}
      <PlanBadge plan={plan} size="sm" />
    </span>
  );
}
