/*
 * The account's profile photo, for the pixel avatar (idea 8, profiles).
 * Fetched once each time the signed-in account changes, through the Rust side
 * with the session (the page never talks to Google), and kept in memory only.
 */
import { useEffect, useState } from 'react';
import { bridge } from '@/bridge';
import type { AccountView } from '@/bridge/areas/plan';

/** What changes the photo: signing in, out, or into another account. '' means no photo to fetch. */
export function photoKey(view: Pick<AccountView, 'signedIn' | 'hasPhoto' | 'accountId'> | null | undefined): string {
  return view?.signedIn && view.hasPhoto ? `photo:${view.accountId ?? 'signed-in'}` : '';
}

export function usePhoto(view: AccountView | null | undefined): Uint8Array | null {
  const key = photoKey(view);
  const [photo, setPhoto] = useState<{ key: string; bytes: Uint8Array | null }>({ key: '', bytes: null });
  useEffect(() => {
    if (!key) return;
    let live = true;
    void bridge.plan
      .photo()
      .then((bytes) => {
        if (live) setPhoto({ key, bytes });
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [key]);
  return key && photo.key === key ? photo.bytes : null;
}
