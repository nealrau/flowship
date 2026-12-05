/*
 * Right after the greeting that carries the user's name (Home), before the
 * other title markers: the pixel avatar and @username when signed in, and the
 * Premium badge for Premium. Free without an account shows nothing.
 * Owner: builder-paid.
 */
import type { ReactNode } from 'react';
import { PlanBadge } from '@ui/PlanBadge';
import { AccountBadge } from './account-badge';
import { usePhoto } from './use-photo';
import { usePlan } from './use-plan';

export function PlanMark({ show = true, children }: { show?: boolean; children?: ReactNode }) {
  const { view } = usePlan();
  const photo = usePhoto(show ? view : null);
  const signedIn = show && Boolean(view?.signedIn);
  const premium = signedIn && view?.plan === 'premium';
  if (!signedIn) return <>{children}</>;
  return (
    <span className="inline-flex items-center gap-2">
      <AccountBadge view={view} photo={photo} size={32} />
      {premium && <PlanBadge plan="premium" size="sm" />}
      {children}
    </span>
  );
}
