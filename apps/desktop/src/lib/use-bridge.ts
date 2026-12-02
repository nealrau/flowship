/*
 * React hooks over the native bridge. Each hook loads once, then follows the
 * matching native event so every window stays in sync.
 */
import { useCallback, useEffect, useRef, useState } from 'react';
import { bridge } from '@/bridge';
import type {
  BubbleSnapshot, DictionaryEntry, HistoryEntry, ModelInfo, PermissionStatus, Settings, Snippet, SystemInfo, UpdateStatus,
} from '@/bridge/types';

export function useSettings() {
  const [settings, setSettings] = useState<Settings | null>(null);
  useEffect(() => {
    void bridge.settings.get().then(setSettings);
  }, []);
  const update = useCallback(async (patch: Partial<Settings>) => {
    setSettings((s) => (s ? { ...s, ...patch } : s));
    setSettings(await bridge.settings.set(patch));
  }, []);
  return { settings, update };
}

export function useSystemInfo() {
  const [info, setInfo] = useState<SystemInfo | null>(null);
  useEffect(() => {
    void bridge.system.info().then(setInfo);
  }, []);
  return info;
}

export function usePermissions() {
  const [status, setStatus] = useState<PermissionStatus | null>(null);
  useEffect(() => {
    void bridge.system.permissions().then(setStatus);
    return bridge.on('permissions', setStatus);
  }, []);
  return status;
}

export function useHistory(query: string) {
  const [rows, setRows] = useState<HistoryEntry[]>([]);
  const [version, setVersion] = useState(0);
  useEffect(() => {
    let live = true;
    const t = setTimeout(() => {
      void bridge.history.list({ query, limit: 300 }).then((r) => live && setRows(r));
    }, 120);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [query, version]);
  useEffect(() => bridge.on('history', () => setVersion((v) => v + 1)), []);
  const refresh = useCallback(() => setVersion((v) => v + 1), []);
  return { rows, refresh };
}

export function useDictionary() {
  const [entries, setEntries] = useState<DictionaryEntry[]>([]);
  const refresh = useCallback(() => void bridge.dictionary.list().then(setEntries), []);
  useEffect(() => {
    refresh();
    return bridge.on('learned-word', refresh);
  }, [refresh]);
  return { entries, refresh };
}

export function useSnippets() {
  const [snippets, setSnippets] = useState<Snippet[]>([]);
  const refresh = useCallback(() => void bridge.snippets.list().then(setSnippets), []);
  useEffect(refresh, [refresh]);
  return { snippets, refresh };
}

export function useModels() {
  const [models, setModels] = useState<ModelInfo[]>([]);
  useEffect(() => {
    void bridge.models.list().then(setModels);
    return bridge.on('model-progress', (p) =>
      setModels((ms) => ms.map((m) => (m.id === p.id ? { ...m, progress: p.progress, status: p.status } : m))),
    );
  }, []);
  return models;
}

export function useUpdates() {
  const [status, setStatus] = useState<UpdateStatus | null>(null);
  useEffect(() => {
    void bridge.updates.status().then(setStatus);
    return bridge.on('update', setStatus);
  }, []);
  return status;
}

/** Live bubble state plus a level getter that never re-renders. */
export function useDictationLive() {
  const [snapshot, setSnapshot] = useState<BubbleSnapshot>({ state: 'hidden' });
  const level = useRef(0);
  useEffect(() => {
    const offs = [
      bridge.on('bubble', setSnapshot),
      bridge.on('level', (l) => {
        level.current = l;
      }),
    ];
    return () => offs.forEach((off) => off());
  }, []);
  const getLevel = useCallback(() => level.current, []);
  return { snapshot, getLevel };
}
