/*
 * Agent's optional remote model. Off by default. The native side has no
 * setting for it yet, so for now the choice lives in this window's storage;
 * any screen can read it with useAgentRemoteModel() and stays in sync.
 */
import { useCallback, useEffect, useState } from 'react';

const KEY = 'flowship-agent-remote-model';
const EVENT = 'flowship:agent-remote-model';

function read(): boolean {
  try {
    return window.localStorage.getItem(KEY) === 'on';
  } catch {
    return false;
  }
}

/** [on, set]. Storage can be unavailable; the switch still works for this session. */
export function useAgentRemoteModel(): [boolean, (on: boolean) => void] {
  const [on, setOn] = useState(read);
  useEffect(() => {
    const sync = () => setOn(read());
    window.addEventListener(EVENT, sync);
    window.addEventListener('storage', sync);
    return () => {
      window.removeEventListener(EVENT, sync);
      window.removeEventListener('storage', sync);
    };
  }, []);
  const set = useCallback((next: boolean) => {
    try {
      window.localStorage.setItem(KEY, next ? 'on' : 'off');
    } catch {
      /* Private windows can refuse storage; keep the choice in memory. */
    }
    setOn(next);
    window.dispatchEvent(new Event(EVENT));
  }, []);
  return [on, set];
}
