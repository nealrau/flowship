/*
 * The pages of Settings > Flow (Behavior, The notch, Models; Abilities is in
 * abilities.tsx, Voice and Wake word in their own files) and of Settings >
 * Rules and access (Permissions, Custom rules, Folders). Each page fits the
 * window on its own. settings-screen.tsx draws the section's heading and tabs.
 */
import { useEffect, useId, useState } from 'react';
import { bridge } from '@/bridge';
import { ghostDefaults } from '@/bridge/areas/ghost';
import type { ProviderKeyStatus } from '@/bridge/types';
import { PROVIDERS } from '@/lib/providers';
import { Button } from '@ui/components/button';
import { Switch } from '@ui/components/switch';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { useAgentRemoteModel } from '../agent-remote';
import { useMain } from '../context';
import { LinkButton, MarkNote, Note, Panel, Rule } from '../kit';
import { SettingsPageBody } from '../pages';
import { pageTitleId } from '../routes';
import { RunsWhere, providerPhrase } from '../runs-where';
import { HAPTICS_LABEL } from '../settings-sections';
import { ConverseSwitches } from './converse-settings';
import { CustomRulesEditor } from './custom-rules';
import { EXECUTION_LINE, ExecutionPicker, PACE_LINE, PacePicker } from './execution';
import { FLOW } from './flow';
import { FoldersSettings } from './folders-settings';
import { ObviousSwitch } from './obvious-settings';
import { HARD_LIMITS, PERMISSIONS, PERMISSION_INFO, PermissionLine, PermissionPicker, useAgentPermission } from './permission';
import { useAgent } from './use-agent';

/** The saved Code keys, read again when the remote switch changes. */
export function useCodeKey(deps: unknown): ProviderKeyStatus | null | undefined {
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

export const ANSWER_KEYS_LABEL = `Answer ${FLOW}'s questions with Tab and Esc`;
export const ANSWER_KEYS_LINE = `When ${FLOW} asks for your OK, Tab allows the question on top and Esc denies it, from any app, once it has been on screen for a moment. Payments and installs still need a click to allow.`;

export const DRAW_LABEL = `${FLOW} can draw on the screen`;
export const DRAW_LINE = `When you ask where something is or how to do something, ${FLOW} points at it with arrows, circles, numbers and short notes over your apps. They never take a click; Esc or Clear in the notch takes them away.`;
export const POINTER_LABEL = `Let ${FLOW} use the pointer for a moment when an app needs it`;
export const POINTER_LINE = `Some pages and apps, like a drawing in Safari, ignore ${FLOW}'s own clicks. In Watch mode ${FLOW} then borrows your pointer for a split second, only while you are not moving it, and puts it right back. Never in Ghost mode.`;
export const WEB_LABEL = `${FLOW} can search the web`;
export const WEB_LINE = `When a task or a question needs facts, like the weather or a score, ${FLOW} searches DuckDuckGo and reads a few pages, or uses Anthropic's web search with an Anthropic key. Only the words of your request are searched, never what is on your screen.`;

/** Where a Flow page runs, after the Flow heading: the Models page and, with the remote model on, the planning pages use the cloud. */
export function FlowMarker({ page }: { page: string }) {
  const [remote] = useAgentRemoteModel();
  const key = useCodeKey(remote);
  const cloud = page === 'models' || (remote && (page === 'behavior' || page === 'abilities'));
  return cloud ? <RunsWhere where="cloud" what={`Agent requests go to ${providerPhrase(key?.provider)}`} /> : <RunsWhere where="local" />;
}

/* ------------------------------------------------------------ Flow > Behavior */

/** How a plan runs, when Flow pauses, talking to it while it works, and Obvious mode. */
export function BehaviorPage() {
  const { settings, updateSettings, go } = useMain();
  const execution = settings?.agentExecution ?? 'watch';
  const permission = useAgentPermission();
  const executionLineId = useId();
  const permissionLineId = useId();
  const paceLineId = useId();
  const pace = settings?.agentPace ?? 'fast';
  return (
    <SettingsPageBody titleId={pageTitleId('behavior')} title="Behavior">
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
        <div className="flex flex-col gap-2" data-setting="agent-pace">
          <PacePicker value={pace} disabled={!settings} describedBy={paceLineId} onChange={(agentPace) => void updateSettings({ agentPace })} className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2" />
          <p id={paceLineId} className="text-[13px] leading-5 text-ink-muted">
            {PACE_LINE[pace]}
          </p>
        </div>
        <Rule />
        <div className="flex flex-col gap-2">
          <PermissionPicker
            permission={permission}
            label={`When ${FLOW} pauses`}
            describedBy={permissionLineId}
            className="justify-between"
            extra={
              permission.mode === 'custom' ? (
                <Button size="sm" variant="ghost" icon={<PixelIcon name="sliders" />} onClick={() => go('settings', { section: 'access', page: 'rules' })}>
                  Edit rules
                </Button>
              ) : null
            }
          />
          <PermissionLine mode={permission.mode} id={permissionLineId} />
        </div>
        <Rule />
        <ConverseSwitches
          listen={settings?.agentListenDuringTasks ?? true}
          progress={settings?.agentSpokenProgress ?? false}
          ready={Boolean(settings)}
          onListen={(agentListenDuringTasks) => void updateSettings({ agentListenDuringTasks })}
          onProgress={(agentSpokenProgress) => void updateSettings({ agentSpokenProgress })}
        />
        <Rule />
        <ObviousSwitch on={settings?.obviousMode ?? true} ready={Boolean(settings)} onChange={(obviousMode) => void updateSettings({ obviousMode })} />
      </Panel>
      <Note icon="lock">In every mode: {HARD_LIMITS}</Note>
    </SettingsPageBody>
  );
}

/* ------------------------------------------------------------ Flow > The notch */

/** Flow beside the pointer. The notch's taps on the trackpad live in General > Sound and feel, linked from here. */
export function NotchPage() {
  const { settings, updateSettings, go } = useMain();
  const haptics = settings?.ghost?.haptics ?? true;
  return (
    <SettingsPageBody titleId={pageTitleId('notch')} title="The notch" description={`${FLOW} lives in the notch at the top of your screen. It listens, works and answers there.`}>
      <Panel tone="quiet" className="px-4 py-4">
        <Switch
          checked={settings?.ghost?.companion ?? true}
          disabled={!settings}
          onCheckedChange={(companion) => void updateSettings({ ghost: { ...(settings?.ghost ?? ghostDefaults), companion } })}
          label={`${FLOW} beside the pointer`}
          description={`While ${FLOW} listens, works or speaks, its mark sits beside your pointer with its short answers, and shows where it acts. It never takes a click.`}
        />
      </Panel>
      <Note icon="notch">
        {HAPTICS_LABEL} is {haptics ? 'on' : 'off'}: taps on the trackpad at the notch.{' '}
        <LinkButton onClick={() => go('settings', { section: 'general', page: 'sound', focus: true })}>Change it in Sound and feel</LinkButton>
      </Note>
    </SettingsPageBody>
  );
}

/* ------------------------------------------------------------ Flow > Models */

/** The remote model switch, and where the models on this Mac are chosen (Dictation > Polish model, Performance). */
export function ModelsPage() {
  const { go } = useMain();
  const [remote, setRemote] = useAgentRemoteModel();
  const key = useCodeKey(remote);
  const descriptionId = useId();
  return (
    <SettingsPageBody titleId={pageTitleId('models')} title="Models">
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
      <Panel tone="quiet" className="flex flex-col gap-2 px-4 py-4">
        <p className="flex items-start gap-3 text-[14px] leading-6 text-ink">
          <PixelIcon name="chip" className="mt-[3px] shrink-0" />
          <span>Without a remote model, Agent works with the models on this Mac.</span>
        </p>
        <p className="flex flex-wrap gap-x-4 gap-y-1 pl-7 text-[13px] leading-5 text-ink-muted">
          <LinkButton onClick={() => go('settings', { section: 'dictation', page: 'polish', focus: true })}>Polish model</LinkButton>
          <LinkButton onClick={() => go('settings', { section: 'performance', focus: true })}>Performance</LinkButton>
        </p>
      </Panel>
    </SettingsPageBody>
  );
}

/* ------------------------------------------------------------ Rules and access */

/** The four permission modes, each in a line, and the mode in use. Flow > Behavior has the same picker. */
export function PermissionsPage() {
  const { go, settings, updateSettings } = useMain();
  const permission = useAgentPermission();
  const lineId = useId();
  return (
    <SettingsPageBody titleId={pageTitleId('permissions')} title="Permissions" description={`How often ${FLOW} stops for your OK before a step.`}>
      <Panel tone="quiet" className="flex flex-col gap-3 px-4 py-4">
        <PermissionPicker permission={permission} label={`When ${FLOW} pauses`} describedBy={lineId} className="justify-between" />
        <PermissionLine mode={permission.mode} id={lineId} />
      </Panel>
      <Panel tone="quiet" className="px-4 py-1">
        <ul aria-label="Permission modes" className="flex flex-col">
          {PERMISSIONS.map((p, i) => (
            <li key={p.value}>
              {i > 0 && <Rule />}
              <p className="flex items-start gap-3 py-2.5 text-[14px] leading-6 text-ink-muted">
                <PixelIcon name={p.icon} className="mt-[3px] shrink-0 text-ink" />
                <span>
                  <span className="font-pixel text-px-1 text-ink">{p.label}</span> {p.line}
                  {p.value === 'custom' && (
                    <>
                      {' '}
                      <LinkButton onClick={() => go('settings', { section: 'access', page: 'rules', focus: true })}>Custom rules</LinkButton>
                    </>
                  )}
                </span>
              </p>
            </li>
          ))}
        </ul>
      </Panel>
      <Panel tone="quiet" className="px-4 py-4">
        <Switch
          checked={settings?.ghost?.answerKeys ?? true}
          disabled={!settings}
          onCheckedChange={(answerKeys) => void updateSettings({ ghost: { ...ghostDefaults, ...settings?.ghost, answerKeys } })}
          label={ANSWER_KEYS_LABEL}
          description={ANSWER_KEYS_LINE}
          data-setting="answer-keys"
        />
      </Panel>
      <Note icon="lock">In every mode: {HARD_LIMITS}</Note>
      <p className="text-[13px] leading-5 text-ink-muted">
        Other agents have a mode of their own.{' '}
        <LinkButton onClick={() => go('settings', { section: 'access', page: 'other-agents', focus: true })}>Other agents</LinkButton>
      </p>
    </SettingsPageBody>
  );
}

export function RulesPage() {
  const permission = useAgentPermission();
  const { seenTools } = useAgent();
  return (
    <SettingsPageBody titleId={pageTitleId('rules')} title="Custom rules" className="gap-3">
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
    </SettingsPageBody>
  );
}

export function FoldersPage() {
  return (
    <SettingsPageBody titleId={pageTitleId('folders')} title="Folders">
      <Panel tone="quiet" className="px-4 py-4">
        <FoldersSettings />
      </Panel>
    </SettingsPageBody>
  );
}
