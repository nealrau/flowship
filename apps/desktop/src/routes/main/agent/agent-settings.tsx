/*
 * Settings > Agent, in pages with tabs at the top: Permissions (how a plan
 * runs, when Flow pauses, listening while it works, and hearing the Mac's
 * sound), Custom rules, Voice,
 * Folders, and Remote model.
 * Each page fits the window on its own.
 */
import { useEffect, useId, useState } from 'react';
import { bridge } from '@/bridge';
import { abilityDefaults } from '@/bridge/areas/abilities';
import { ghostDefaults } from '@/bridge/areas/ghost';
import { hearDefaults } from '@/bridge/areas/hear';
import type { ProviderKeyStatus } from '@/bridge/types';
import { PROVIDERS } from '@/lib/providers';
import { Button } from '@ui/components/button';
import { Switch } from '@ui/components/switch';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useAgentRemoteModel } from '../agent-remote';
import { useMain } from '../context';
import { LinkButton, MarkNote, Note, Panel, Rule } from '../kit';
import { PagePanel, PageTabs, SettingsPage } from '../pages';
import { sectionPages } from '../routes';
import { RunsWhere, providerPhrase } from '../runs-where';
import { ConverseSwitches } from './converse-settings';
import { CustomRulesEditor } from './custom-rules';
import { EXECUTION_LINE, ExecutionPicker } from './execution';
import { FLOW } from './flow';
import { FoldersSettings } from './folders-settings';
import { HearSwitch } from './hear-settings';
import { ObviousSwitch } from './obvious-settings';
import { HARD_LIMITS, PERMISSION_INFO, PermissionLine, PermissionPicker, useAgentPermission } from './permission';
import { useAgent } from './use-agent';
import { VoiceSettings } from './voice-settings';
import { WakeSettings } from './wake-settings';

/** The saved Code keys, read again when the remote switch changes. */
function useCodeKey(deps: unknown): ProviderKeyStatus | null | undefined {
  const [keys, setKeys] = useState<ProviderKeyStatus[] | null>(null);
  useEffect(() => {
    let live = true;
    void bridge.code
      .keys()
      .then((list) => live && setKeys(list))
      .catch(() => live && setKeys([]));
    return () => {
      live = false;
    };
  }, [deps]);
  return keys === null ? undefined : (keys[0] ?? null);
}

export const DRAW_LABEL = `${FLOW} can draw on the screen`;
export const DRAW_LINE = `When you ask where something is or how to do something, ${FLOW} points at it with arrows, circles, numbers and short notes over your apps. They never take a click; Esc or Clear in the notch takes them away.`;
export const WEB_LABEL = `${FLOW} can search the web`;
export const WEB_LINE = `When a task or a question needs facts, like the weather or a score, ${FLOW} searches DuckDuckGo and reads a few pages, or uses Anthropic's web search with an Anthropic key. Only the words of your request are searched, never what is on your screen.`;

function PermissionsPage() {
  const { settings, updateSettings, go } = useMain();
  const execution = settings?.agentExecution ?? 'watch';
  const permission = useAgentPermission();
  const executionLineId = useId();
  const permissionLineId = useId();
  return (
    <div className="flex flex-col gap-4">
      <Panel tone="quiet" className="flex flex-col gap-4 px-4 py-4">
        <div className="flex flex-col gap-2">
          <ExecutionPicker
            label={`While ${FLOW} works`}
            value={execution}
            disabled={!settings}
            describedBy={executionLineId}
            onChange={(agentExecution) => void updateSettings({ agentExecution })}
            className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2"
          />
          <p id={executionLineId} className="text-[13px] leading-5 text-ink-muted">
            {EXECUTION_LINE[execution]}
          </p>
        </div>
        <Rule />
        <Switch
          checked={settings?.ghost?.companion ?? true}
          disabled={!settings}
          onCheckedChange={(companion) => void updateSettings({ ghost: { ...(settings?.ghost ?? ghostDefaults), companion } })}
          label={`${FLOW} beside the pointer`}
          description={`While ${FLOW} listens, works or speaks, its mark sits beside your pointer with its short answers, and shows where it acts. It never takes a click.`}
        />
        <Rule />
        <Switch
          checked={settings?.ghost?.haptics ?? true}
          disabled={!settings}
          onCheckedChange={(haptics) => void updateSettings({ ghost: { ...(settings?.ghost ?? ghostDefaults), haptics } })}
          label="Feel the notch"
          description={`A tap on the trackpad when your pointer reaches or leaves the notch, a firmer one when ${FLOW} starts listening, and a double tap when its answer is ready.`}
        />
        <Rule />
        <ConverseSwitches
          listen={settings?.agentListenDuringTasks ?? true}
          progress={settings?.agentSpokenProgress ?? false}
          ready={Boolean(settings)}
          onListen={(agentListenDuringTasks) => void updateSettings({ agentListenDuringTasks })}
          onProgress={(agentSpokenProgress) => void updateSettings({ agentSpokenProgress })}
        />
        <Rule />
        <Switch
          checked={settings?.abilities?.draw ?? true}
          disabled={!settings}
          onCheckedChange={(draw) => void updateSettings({ abilities: { ...(settings?.abilities ?? abilityDefaults), draw } })}
          label={DRAW_LABEL}
          description={DRAW_LINE}
        />
        <Rule />
        <Switch
          checked={settings?.abilities?.webSearch ?? true}
          disabled={!settings}
          onCheckedChange={(webSearch) => void updateSettings({ abilities: { ...(settings?.abilities ?? abilityDefaults), webSearch } })}
          label={WEB_LABEL}
          description={WEB_LINE}
        />
        <Rule />
        <HearSwitch on={settings?.hear?.macSound ?? true} ready={Boolean(settings)} onChange={(macSound) => void updateSettings({ hear: { ...(settings?.hear ?? hearDefaults), macSound } })} />
        <Rule />
        <div className="flex flex-col gap-2">
          <PermissionPicker
            permission={permission}
            label={`When ${FLOW} pauses`}
            describedBy={permissionLineId}
            className="justify-between"
            extra={
              permission.mode === 'custom' ? (
                <Button size="sm" variant="ghost" icon={<PixelIcon name="sliders" />} onClick={() => go('settings', { section: 'agent', page: 'rules' })}>
                  Edit rules
                </Button>
              ) : null
            }
          />
          <PermissionLine mode={permission.mode} id={permissionLineId} />
        </div>
        <Rule />
        <ObviousSwitch on={settings?.obviousMode ?? true} ready={Boolean(settings)} onChange={(obviousMode) => void updateSettings({ obviousMode })} />
      </Panel>
      <Note icon="lock">In every mode: {HARD_LIMITS}</Note>
    </div>
  );
}

function RulesPage() {
  const permission = useAgentPermission();
  const { seenTools } = useAgent();
  return (
    <div className="flex flex-col gap-3">
      {permission.mode !== 'custom' && permission.ready && (
        <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
          <Note icon="mode-custom">
            Custom mode only. {FLOW} is in {PERMISSION_INFO[permission.mode].label} now.
          </Note>
          <Button size="sm" onClick={() => permission.setMode('custom')}>
            Use Custom
          </Button>
        </div>
      )}
      <CustomRulesEditor rules={permission.rules} onChange={permission.setRules} seenTools={seenTools()} />
    </div>
  );
}

function RemotePage() {
  const { go } = useMain();
  const [remote, setRemote] = useAgentRemoteModel();
  const key = useCodeKey(remote);
  const descriptionId = useId();
  return (
    <Panel tone="quiet" className="flex flex-col gap-3 px-4 py-4">
      <Switch
        checked={remote}
        onCheckedChange={setRemote}
        label="Use a remote model for Agent"
        description={`Your requests and the context ${FLOW} needs go to ${providerPhrase(key?.provider)}. Everything else stays on this Mac.`}
        aria-describedby={descriptionId}
      />
      <span id={descriptionId} className="sr-only">
        Leaves your Mac
      </span>
      {remote &&
        key !== undefined &&
        (key ? (
          <Note icon="key">
            Uses your {PROVIDERS[key.provider].name} key ({key.hint}).
          </Note>
        ) : (
          <div className="flex flex-col gap-2">
            <MarkNote>No Code key is saved, so Agent keeps using the model on this Mac.</MarkNote>
            <p className="pl-6 text-[13px] leading-5 text-ink-muted">
              <LinkButton onClick={() => go('code', { page: 'setup', focus: true })}>Add a key in Code</LinkButton>
            </p>
          </div>
        ))}
    </Panel>
  );
}

export function AgentSection({ page }: { page?: string } = {}) {
  const pages = sectionPages('agent');
  const current = pages.some((p) => p.id === page) ? (page as string) : 'permissions';
  const [remote] = useAgentRemoteModel();
  const key = useCodeKey(remote);
  const idBase = 'settings-agent';
  // The Remote model page is about the cloud; the others follow the switch.
  const cloud = current === 'remote' || (remote && current !== 'voice' && current !== 'folders' && current !== 'wake');
  return (
    <SettingsPage
      section="agent"
      title="Agent"
      marker={cloud ? <RunsWhere where="cloud" what={`Agent requests go to ${providerPhrase(key?.provider)}`} /> : <RunsWhere where="local" />}
      tabs={<PageTabs view="settings" section="agent" pages={pages} current={current} label="Agent settings pages" idBase={idBase} />}
    >
      <PagePanel idBase={idBase} page={current}>
        {current === 'permissions' && <PermissionsPage />}
        {current === 'rules' && <RulesPage />}
        {current === 'voice' && <VoiceSettings />}
        {current === 'wake' && <WakeSettings />}
        {current === 'folders' && (
          <Panel tone="quiet" className="px-4 py-4">
            <FoldersSettings />
          </Panel>
        )}
        {current === 'remote' && <RemotePage />}
      </PagePanel>
    </SettingsPage>
  );
}
