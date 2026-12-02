/*
 * The main window's one copy of the settings. Like useSettings in
 * lib/use-bridge.ts, plus reload(): other surfaces (the Agent screen's own
 * selector, onboarding, the menu bar) write settings straight to the bridge,
 * and the bridge sends no event for that, so the window reads them again when
 * the screen changes or the window comes back into focus.
 */
import { useCallback, useEffect, useState } from 'react';
import { bridge } from '@/bridge';
import type { Settings } from '@/bridge/types';

export function useMainSettings() {
  const [settings, setSettings] = useState<Settings | null>(null);

  const reload = useCallback(async () => {
    setSettings(await bridge.settings.get());
  }, []);

  const update = useCallback(async (patch: Partial<Settings>) => {
    setSettings((s) => (s ? { ...s, ...patch } : s));
    setSettings(await bridge.settings.set(patch));
  }, []);

  useEffect(() => {
    void reload();
    const onFocus = () => void reload();
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [reload]);

  return { settings, update, reload };
}
