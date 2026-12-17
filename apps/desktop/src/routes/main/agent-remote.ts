/*
 * Agent's optional remote model, the Settings field agentRemoteModel (off by
 * default). When it is on and a Code key is saved, the native side plans with
 * that provider and keeps the on-device model as the fallback. Any screen can
 * read it with useAgentRemoteModel().
 */
import { useCallback, useContext, useEffect, useState } from 'react';
import { bridge } from '@/bridge';
import type { ProviderId } from '@/bridge/types';
import { PROVIDERS } from '@/lib/providers';
import { MainContext } from './context';

/** Where earlier builds kept the switch, before the setting existed. */
const OLD_KEY = 'flowship-agent-remote-model';

/** [on, set]. */
export function useAgentRemoteModel(): [boolean, (on: boolean) => void] {
  const main = useContext(MainContext);
  const settings = main?.settings;
  const on = settings?.agentRemoteModel ?? false;
  const set = useCallback((next: boolean) => void main?.updateSettings({ agentRemoteModel: next }), [main]);

  // Carry over a switch turned on in an earlier build, once.
  useEffect(() => {
    if (!settings) return;
    try {
      const old = window.localStorage.getItem(OLD_KEY);
      if (old === null) return;
      window.localStorage.removeItem(OLD_KEY);
      if (old === 'on' && !settings.agentRemoteModel) set(true);
    } catch {
      /* Storage can be unavailable; the setting is what counts. */
    }
  }, [settings, set]);

  return [on, set];
}

/** The provider Agent plans with when the remote model is on and a Code key is saved, by name; null on this Mac. */
export function useCloudProvider(): string | null {
  const [remote] = useAgentRemoteModel();
  const [provider, setProvider] = useState<ProviderId | null>(null);
  useEffect(() => {
    if (!remote) {
      setProvider(null);
      return;
    }
    let live = true;
    bridge.code
      .keys()
      .then((keys) => live && setProvider(keys[0]?.provider ?? null))
      .catch(() => live && setProvider(null));
    return () => {
      live = false;
    };
  }, [remote]);
  return remote && provider ? PROVIDERS[provider].name : null;
}
