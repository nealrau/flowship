/*
 * Native bridge: every method maps to a Tauri command in src-tauri/src/commands.rs
 * (snake_case names), every event to an app-wide Tauri event.
 */
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Bridge, BridgeEvents } from './types';
import { scheduleTauri } from './areas/schedule';
import { abilityTauri } from './areas/abilities';
import { askTauri } from './areas/ask';
import { browserTauri } from './areas/browser';
import { buddyTauri } from './areas/buddies';
import { converseTauri } from './areas/converse';
import { deviceTauri } from './areas/device';
import { emergencyTauri } from './areas/emergency';
import { ghostTauri } from './areas/ghost';
import { lessonTauri } from './areas/lesson';
import { planTauri } from './areas/plan';
import { privacyTauri } from './areas/privacy';
import { providerTauri } from './areas/providers';
import { restrictedTauri } from './areas/restricted';
import { triggerTauri } from './areas/triggers';

const call = <T>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);

export const tauriBridge: Bridge = {
  native: true,
  on<K extends keyof BridgeEvents>(event: K, handler: (payload: BridgeEvents[K]) => void) {
    let stop: (() => void) | undefined;
    let cancelled = false;
    void listen<BridgeEvents[K]>(event, (e) => handler(e.payload)).then((un) => {
      if (cancelled) un();
      else stop = un;
    });
    return () => {
      cancelled = true;
      stop?.();
    };
  },
  dictation: {
    start: (options) => call('dictation_start', { handsFree: options?.handsFree ?? false, command: options?.command ?? false }),
    stop: () => call('dictation_stop'),
    cancel: () => call('dictation_cancel'),
    undo: () => call('dictation_undo'),
    copyLast: () => call('dictation_copy_last'),
    action: () => call('dictation_action'),
    snapshot: () => call('dictation_snapshot'),
    process: (raw, appBundleId) => call('dictation_process', { raw, appBundleId: appBundleId ?? null }),
  },
  history: {
    list: (q) => call('history_list', { query: q ?? {} }),
    remove: (id) => call('history_remove', { id }),
    clear: () => call('history_clear'),
    copy: (id) => call('history_copy', { id }),
  },
  dictionary: {
    list: () => call('dictionary_list'),
    upsert: (entry) => call('dictionary_upsert', { entry }),
    remove: (id) => call('dictionary_remove', { id }),
  },
  context: {
    status: () => call('context_status'),
    scan: () => call('context_scan'),
    list: (q) => call('context_list', { query: q.query ?? null, kind: q.kind ?? null, offset: q.offset, limit: q.limit }),
    remove: (id) => call('context_remove', { id }),
    restore: (entry) => call('context_restore', { entry }),
    openPrivacy: (pane) => call('context_open_privacy', { pane }),
  },
  snippets: {
    list: () => call('snippets_list'),
    upsert: (snippet) => call('snippets_upsert', { snippet }),
    remove: (id) => call('snippets_remove', { id }),
  },
  settings: {
    get: () => call('settings_get'),
    set: (patch) => call('settings_set', { patch }),
  },
  system: {
    info: () => call('system_info'),
    permissions: () => call('system_permissions'),
    requestPermission: (kind) => call('system_request_permission', { kind }),
    openSettingsPane: (pane) => call('system_open_settings_pane', { pane }),
    fixGlobeKey: () => call('system_fix_globe_key'),
    completeOnboarding: () => call('system_complete_onboarding'),
    onboardingDone: () => call('system_onboarding_done'),
  },
  models: {
    list: () => call('models_list'),
    download: (id) => call('models_download', { id }),
    cancel: (id) => call('models_cancel', { id }),
    remove: (id) => call('models_remove', { id }),
  },
  agent: {
    plan: (request) => call('agent_plan', { request }),
    approve: (planId, stepId) => call('agent_approve', { planId, stepId }),
    deny: (planId, stepId) => call('agent_deny', { planId, stepId }),
    run: (planId) => call('agent_run', { planId }),
    stop: (planId) => call('agent_stop', { planId }),
    killSwitch: () => call('kill_switch'),
    continuation: () => call('continuation_pending'),
    continueTask: () => call('continuation_continue'),
    discardContinuation: () => call('continuation_discard'),
    taskAnswer: (requestId, allow) => call('agent_task_answer', { requestId, allow }),
    taskNote: (planId, text) => call('agent_task_note', { planId, text }),
    overlayHits: (rects) => call('agent_overlay_hits', { rects }),
    overlayNotch: () => call('agent_overlay_notch'),
    openNote: () => call('agent_open_note'),
    noteBegin: () => call('agent_note_begin'),
    noteEnd: (why) => call('agent_note_end', { why }),
    log: () => call('agent_log'),
    undo: (entryId) => call('agent_undo', { entryId }),
  },
  stats: {
    get: () => call('stats_get'),
    reset: () => call('stats_reset'),
  },
  mcp: {
    clients: () => call('mcp_clients'),
    setClient: (id, allow) => call('mcp_set_client', { id, allow }),
    forget: (id) => call('mcp_forget', { id }),
    stop: (id) => call('mcp_stop', { id: id ?? null }),
    serverPath: () => call('mcp_server_path'),
  },
  voice: {
    list: () => call('voice_list'),
    preview: (voiceId, options) => call('voice_preview', { voiceId, text: options?.text ?? null, tuning: options?.tuning ?? null }),
    speak: (text, options) => call('voice_speak', { text, id: options?.id ?? null, voiceId: options?.voiceId ?? null }),
    stop: () => call('voice_stop'),
  },
  updates: {
    status: () => call('updates_status'),
    check: () => call('updates_check'),
    installAndRelaunch: () => call('updates_install'),
    networkBack: () => call('updates_network_back'),
    dismissNotice: () => call('updates_dismiss_notice'),
  },
  code: {
    keys: () => call('code_keys'),
    saveKey: (key, options) => call('code_save_key', { key, baseUrl: options?.baseUrl ?? null, model: options?.model ?? null, provider: options?.provider ?? null }),
    removeKey: (provider) => call('code_remove_key', { provider }),
    models: (provider, options) => call('code_models', { provider, key: options?.key ?? null, baseUrl: options?.baseUrl ?? null }),
    useKey: (provider) => call('code_use_key', { provider }),
    setModel: (provider, model) => call('code_set_model', { provider, model }),
    shapeTask: (spoken) => call('code_shape_task', { spoken }),
    start: (task, projectDir) => call('code_start', { task, projectDir }),
    respond: (sessionId, requestId, allow, always) => call('code_respond', { sessionId, requestId, allow, always: always ?? false }),
    stop: (sessionId) => call('code_stop', { sessionId }),
    pickProject: () => call('code_pick_project'),
  },
  triggers: triggerTauri,
  ghost: ghostTauri,
  converse: converseTauri,
  providers: providerTauri,
  buddies: buddyTauri,
  plan: planTauri,
  device: deviceTauri,
  privacy: privacyTauri,
  browser: browserTauri,
  abilities: abilityTauri,
  schedule: scheduleTauri,
  ask: askTauri,
  emergency: emergencyTauri,
  restricted: restrictedTauri,
  lesson: lessonTauri,
};
