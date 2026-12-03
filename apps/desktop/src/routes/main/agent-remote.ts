/*
 * Agent's optional remote model, the Settings field agentRemoteModel (off by
 * default). When it is on and a Code key is saved, the native side plans with
 * that provider and keeps the on-device model as the fallback. Any screen can
 * read it with useAgentRemoteModel().
 */
import { useCallback, useContext, useEffect } from 'react';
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
