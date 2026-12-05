/*
 * The signed-in account at a glance: the pixel avatar and the @username
 * (idea 8, profiles). Used by the Home header, the Account section and the
 * setup. Shows nothing when signed out.
 */
import { PixelAvatar } from '@ui/components/pixel-avatar';
import { cn } from '@ui/components/cn';
import type { AccountView } from '@/bridge/areas/plan';

export function AccountBadge({ view, photo, size = 32, className }: { view: AccountView | null | undefined; photo: Uint8Array | null; size?: number; className?: string }) {
  if (!view?.signedIn) return null;
  const username = view.username ?? null;
  return (
    <span className={cn('inline-flex items-center gap-2', className)}>
      <PixelAvatar photo={photo} username={username} size={size} />
      {username && <span className="font-pixel text-px-1 text-ink">@{username}</span>}
    </span>
  );
}
