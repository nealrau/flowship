/*
 * Settings > Other agents (decision D72): let apps like Claude Code and Codex
 * use Flow for computer use through FlowShip's MCP server. Off by default.
 * Once on: the permission mode for their actions (the same picker as Agent),
 * the apps that asked, and how to connect each kind of app. McpRequests is the
 * prompt that appears, wherever you are in the window, when a new app asks.
 */
import { useContext, useEffect, useId, useRef, useState } from 'react';
import { bridge } from '@/bridge';
import type { McpClient } from '@/bridge/types';
import { setupRecipes, type SetupRecipe } from '@/lib/mcp-setup';
import { Button } from '@ui/components/button';
import { Dialog } from '@ui/components/dialog';
import { FrameLayer } from '@ui/components/pixel';
import { SegmentedControl } from '@ui/components/segmented-control';
import { Switch } from '@ui/components/switch';
import { PixelIcon, type IconName } from '@ui/icons/PixelIcon';
import { MainContext } from '../context';
import { CopyButton, LinkButton, Panel, Section, copyText } from '../kit';
import { sectionDomId } from '../routes';
import { FLOW, APP } from './flow';
import { answerClient, forgetClient, useMcpClients, useMcpPermission, whenText } from './mcp';
import { PERMISSION_INFO, PermissionLine, PermissionPicker } from './permission';

const STATUS: Record<McpClient['status'], { word: string; icon: IconName }> = {
  waiting: { word: 'Asked to use Flow, waiting for you', icon: 'help' },
  allowed: { word: 'Allowed', icon: 'check' },
  denied: { word: 'Not allowed', icon: 'close' },
};

/* ------------------------------------------------------------ the prompt */

/** The question a new app asks, hard to miss: a dialog in the window, and a notice if the window is in the background. */
export function McpRequests() {
  const main = useContext(MainContext);
  const clients = useMcpClients();
  const enabled = main?.settings?.mcpEnabled ?? false;
  const asking = enabled ? clients.find((c) => c.status === 'waiting') : undefined;
  const titleId = useId();
  const bodyId = useId();
  const denyRef = useRef<HTMLButtonElement | null>(null);
  const [busy, setBusy] = useState(false);
  const mode = PERMISSION_INFO[main?.settings?.mcpPermission ?? 'auto'];

  const noticed = useRef(new Set<string>());
  const askingId = asking?.id;
  const askingName = asking?.name;
  useEffect(() => {
    if (!askingId || !askingName || noticed.current.has(askingId)) return;
    noticed.current.add(askingId);
    if (document.hidden || !document.hasFocus())
      main?.notify({ kind: 'warning', title: `${askingName} wants to use ${FLOW}`, message: `Open ${APP} to allow it or not.` });
  }, [askingId, askingName, main]);

  if (!asking) return null;
  const answer = async (allow: boolean) => {
    setBusy(true);
    try {
      await answerClient(asking.id, allow);
      main?.notify({ kind: allow ? 'success' : 'info', title: allow ? `${asking.name} can use ${FLOW}` : `${asking.name} was not allowed`, message: 'Change it any time in Settings, Other agents.' });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      role="alertdialog"
      aria-labelledby={titleId}
      aria-describedby={bodyId}
      initialFocus={denyRef}
      onOpenChange={(open) => {
        if (!open && !busy) void answer(false);
      }}
      className="w-[min(520px,100%)]"
    >
      <div className="flex flex-col gap-4 p-5">
        <h2 id={titleId} className="flex items-start gap-2 font-display text-disp-1 text-ink">
          <PixelIcon name="link" className="mt-0.5 shrink-0" />
          {asking.name} wants to use {FLOW} on this Mac
        </h2>
        <div id={bodyId} className="flex flex-col gap-3 text-[14px] leading-5 text-ink">
          <p>
            If you allow it, {asking.name}
            {asking.version ? ` ${asking.version}` : ''} can see what is on your screen and press, type, and choose things in your apps through {FLOW}.
          </p>
          <p className="flex items-start gap-2 text-ink-muted">
            <PixelIcon name="shield" className="mt-[2px] shrink-0 text-ink" />
            <span>
              In {mode.label} mode {mode.value === 'rogue' ? 'only payments wait for your OK' : 'risky actions wait for your OK, and payments always do'}. {FLOW}{' '}
              never types into password fields or asks for administrator rights, and Esc stops it.
            </span>
          </p>
        </div>
        <div className="flex flex-wrap justify-end gap-2 pt-1">
          <Button ref={denyRef} variant="ghost" disabled={busy} onClick={() => void answer(false)}>
            Don&apos;t allow
          </Button>
          <Button variant="primary" loading={busy} onClick={() => void answer(true)}>
            Allow
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

/* ------------------------------------------------------------- the list */

function ClientRow({ client }: { client: McpClient }) {
  const [busy, setBusy] = useState<string | null>(null);
  const act = async (what: string, task: () => Promise<void>) => {
    setBusy(what);
    try {
      await task();
    } finally {
      setBusy(null);
    }
  };
  const status = STATUS[client.status];
  return (
    <li className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2 border-b border-rule py-3 last:border-b-0">
      <div className="flex min-w-[14rem] flex-1 flex-col gap-1">
        <p className="flex flex-wrap items-baseline gap-x-2">
          <span className="font-pixel text-px-1 text-ink">{client.name}</span>
          {client.version && <span className="text-[13px] leading-5 text-ink-muted">version {client.version}</span>}
        </p>
        <p className="flex items-center gap-1.5 text-[13px] leading-5 text-ink">
          <PixelIcon name={status.icon} className="shrink-0" />
          {status.word}
        </p>
        <p className="text-[13px] leading-5 text-ink-muted">
          Last used: {whenText(client.lastSeen)}. {client.actions} {client.actions === 1 ? 'action' : 'actions'} through {FLOW}.
        </p>
      </div>
      <div className="flex shrink-0 flex-wrap items-center gap-2">
        {client.status !== 'allowed' && (
          <Button size="sm" variant="primary" loading={busy === 'allow'} disabled={Boolean(busy)} onClick={() => void act('allow', () => answerClient(client.id, true))} aria-label={`Allow ${client.name}`}>
            Allow
          </Button>
        )}
        {client.status !== 'denied' && (
          <Button size="sm" loading={busy === 'deny'} disabled={Boolean(busy)} onClick={() => void act('deny', () => answerClient(client.id, false))} aria-label={`Deny ${client.name}`}>
            Deny
          </Button>
        )}
        <Button
          size="sm"
          variant="ghost"
          icon={<PixelIcon name="trash" />}
          loading={busy === 'forget'}
          disabled={Boolean(busy)}
          onClick={() => void act('forget', () => forgetClient(client.id))}
          aria-label={`Forget ${client.name}`}
          title="It has to ask again next time"
        >
          Forget
        </Button>
      </div>
    </li>
  );
}

/* ------------------------------------------------------------ the setup */

function CopyBlock({ text, label, multiline = false }: { text: string; label: string; multiline?: boolean }) {
  return (
    <div className="flex items-start gap-2">
      <div className="relative isolate min-w-0 flex-1">
        <FrameLayer className="[--frame-fill:var(--paper-sunken)]" />
        <pre aria-label={label} className="overflow-x-auto px-3 py-2 font-pixel text-px-1 leading-5 text-ink" tabIndex={0}>
          {multiline ? text : <code>{text}</code>}
        </pre>
      </div>
      <CopyButton onCopy={() => copyText(text)} ariaLabel={`Copy: ${label}`} />
    </div>
  );
}

function RecipePanel({ recipe }: { recipe: SetupRecipe }) {
  return (
    <div className="flex flex-col gap-3">
      <p className="text-[13px] leading-5 text-ink-muted">{recipe.line}</p>
      {recipe.commands?.map((command, i) => (
        <CopyBlock key={command} text={command} label={recipe.commands && recipe.commands.length > 1 ? `Command ${i + 1} of ${recipe.commands.length}` : 'Command'} />
      ))}
      {recipe.file && (
        <div className="flex flex-col gap-2">
          <p className="flex flex-wrap items-center gap-x-2 text-[13px] leading-5 text-ink">
            <PixelIcon name="file" className="shrink-0" />
            {recipe.commands?.length ? 'Or add this to' : 'Add this to'} <span className="font-pixel text-px-1 [overflow-wrap:anywhere]">{recipe.file.path}</span>
          </p>
          <CopyBlock text={recipe.file.snippet} label={`${recipe.file.language.toUpperCase()} for ${recipe.file.path}`} multiline />
        </div>
      )}
    </div>
  );
}

function Setup() {
  const [path, setPath] = useState<string | null>(null);
  const [tab, setTab] = useState<SetupRecipe['id']>('claude-code-plugin');
  const base = useId();
  const headingId = useId();
  useEffect(() => {
    let live = true;
    bridge.mcp
      .serverPath()
      .then((p) => live && setPath(p))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);
  if (!path) return null;
  const recipes = setupRecipes(path);
  const current = recipes.find((r) => r.id === tab) ?? recipes[0];
  const ids = (id: string) => ({ tab: `${base}-tab-${id}`, panel: `${base}-panel-${id}` });
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-3">
      <h3 id={headingId} className="font-pixel text-px-1 text-ink">
        Connect an app
      </h3>
      <SegmentedControl<SetupRecipe['id']>
        kind="tabs"
        size="sm"
        aria-label="Apps to connect"
        value={tab}
        onValueChange={setTab}
        className="flex-wrap self-start"
        options={recipes.map((r) => ({ value: r.id, label: r.title, id: ids(r.id).tab, controls: ids(r.id).panel }))}
      />
      {current && (
        <div role="tabpanel" id={ids(current.id).panel} aria-labelledby={ids(current.id).tab}>
          <RecipePanel recipe={current} />
        </div>
      )}
    </section>
  );
}

/* ---------------------------------------------------------- the section */

export function OtherAgentsSection() {
  const main = useContext(MainContext);
  const settings = main?.settings;
  const enabled = settings?.mcpEnabled ?? false;
  const permission = useMcpPermission();
  const clients = useMcpClients();
  const lineId = useId();
  const listId = useId();
  const id = sectionDomId('other-agents');

  return (
    <Section
      id={id}
      headingId={`${id}-title`}
      title="Other agents"
      description={`Let apps like Claude Code and Codex use ${FLOW} for computer use on this Mac.`}
      className="scroll-mt-6"
    >
      <Panel tone="quiet" className="px-4 py-4">
        <Switch
          checked={enabled}
          disabled={!settings}
          onCheckedChange={(mcpEnabled) => void main?.updateSettings({ mcpEnabled })}
          label={`Let other agents use ${FLOW}`}
          description={`Apps like Claude Code and Codex can read and press things on screen through ${FLOW}. ${APP} still asks first for anything risky, payments always wait for your OK, it never types passwords, and Esc stops them. Off unless you turn it on.`}
        />
      </Panel>

      {enabled && (
        <>
          <Panel tone="quiet" className="flex flex-col gap-3 px-4 py-4">
            <PermissionPicker permission={permission} subject="clients" label="When they pause" describedBy={lineId} className="justify-between" />
            <PermissionLine mode={permission.mode} subject="clients" id={lineId} />
            {permission.mode === 'custom' && (
              <p className="text-[13px] leading-5 text-ink-muted">
                Custom uses the same rules as {FLOW}&apos;s own plans.{' '}
                <LinkButton onClick={() => main?.go('settings', { section: 'agent', focus: true })}>Edit them in Agent</LinkButton>
              </p>
            )}
          </Panel>

          <Panel tone="quiet" className="flex flex-col gap-2 px-4 py-4">
            <h3 id={listId} className="font-pixel text-px-1 text-ink">
              Apps that asked
            </h3>
            {clients.length === 0 ? (
              <p className="py-2 text-[13px] leading-5 text-ink-muted">No app has asked yet. Connect one below, then ask it to use {FLOW}; it will ask you here first.</p>
            ) : (
              <ul aria-labelledby={listId} className="flex flex-col">
                {clients.map((client) => (
                  <ClientRow key={client.id} client={client} />
                ))}
              </ul>
            )}
          </Panel>

          <Panel tone="quiet" className="px-4 py-4">
            <Setup />
          </Panel>
        </>
      )}
    </Section>
  );
}
