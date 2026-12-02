/*
 * Other agents using Flow through MCP (decision D72): the clients that asked,
 * kept outside React so Settings and the approval prompt share one list, and
 * the mcpPermission setting in the same shape as the Agent permission picker.
 */
import { useCallback, useContext, useEffect } from 'react';
import { bridge } from '@/bridge';
import type { AgentPermission, McpClient } from '@/bridge/types';
import { DEFAULT_CUSTOM_RULES } from '@/lib/permissions';
import { MainContext } from '../context';
import type { AgentPermissionState } from './permission';
import { createStore, useStore } from './store';

export const mcpClients = createStore<McpClient[]>([]);

function upsert(next: McpClient) {
  mcpClients.set((list) => [{ ...next }, ...list.filter((c) => c.id !== next.id)]);
}

const unlisten = bridge.on('mcp-client', upsert);
import.meta.hot?.dispose(unlisten);

let loaded = false;
export function loadMcpClients(): void {
  bridge.mcp
    .clients()
    .then((list) => {
      loaded = true;
      mcpClients.set(list.map((c) => ({ ...c })));
    })
    .catch(() => {});
}

export function useMcpClients(): McpClient[] {
  useEffect(() => {
    if (!loaded) loadMcpClients();
  }, []);
  return useStore(mcpClients);
}

export async function answerClient(id: string, allow: boolean): Promise<void> {
  upsert(await bridge.mcp.setClient(id, allow));
}

export async function forgetClient(id: string): Promise<void> {
  await bridge.mcp.forget(id);
  mcpClients.set((list) => list.filter((c) => c.id !== id));
}

/** "just now", "5 min ago", "3:12 PM", or a date. */
export function whenText(iso: string | undefined): string {
  if (!iso) return 'Not yet';
  const at = new Date(iso);
  if (Number.isNaN(at.getTime())) return 'Not yet';
  const minutes = Math.round((Date.now() - at.getTime()) / 60_000);
  if (minutes < 1) return 'Just now';
  if (minutes < 60) return `${minutes} min ago`;
  const sameDay = at.toDateString() === new Date().toDateString();
  return sameDay ? at.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' }) : at.toLocaleDateString([], { month: 'short', day: 'numeric' });
}

/** mcpPermission in the shape PermissionPicker takes. Custom uses the same rules as Flow's own plans. */
export function useMcpPermission(): AgentPermissionState {
  const main = useContext(MainContext);
  const settings = main?.settings;
  const setMode = useCallback((mcpPermission: AgentPermission) => void main?.updateSettings({ mcpPermission }), [main]);
  const setRules = useCallback((agentCustomRules: AgentPermissionState['rules']) => void main?.updateSettings({ agentCustomRules }), [main]);
  return {
    mode: settings?.mcpPermission ?? 'auto',
    rules: settings?.agentCustomRules ?? DEFAULT_CUSTOM_RULES,
    ready: Boolean(settings),
    setMode,
    setRules,
  };
}
