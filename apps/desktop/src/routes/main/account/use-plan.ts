/*
 * The account and plan as the app last heard them (idea 8). Owner: builder-paid.
 * Starts from what the app saved, asks the service when the window gains
 * focus (a purchase finishes in the browser), and follows the "plan" event.
 */
import { useCallback, useEffect, useState } from 'react';
import { bridge } from '@/bridge';
import type { AccountView } from '@/bridge/areas/plan';

export function usePlan() {
  const [view, setView] = useState<AccountView | null>(null);

  const refresh = useCallback(async () => {
    try {
      setView(await bridge.plan.refresh());
    } catch {
      /* offline: keep what we have */
    }
  }, []);

  useEffect(() => {
    let live = true;
    void bridge.plan.status().then((v) => live && setView(v));
    void refresh();
    const off = bridge.on('plan', (v) => setView(v));
    const onFocus = () => void refresh();
    window.addEventListener('focus', onFocus);
    return () => {
      live = false;
      off();
      window.removeEventListener('focus', onFocus);
    };
  }, [refresh]);

  return { view, setView, refresh };
}
