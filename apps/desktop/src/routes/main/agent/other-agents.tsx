/*
 * Settings > Rules and access > Other agents (decision D72): let apps like
 * Claude Code and Codex use Flow for computer use through FlowShip's MCP
 * server. Off by default. The page has the switch and the permission mode for
 * their actions (the same picker as Flow's), and a row for each of its two
 * sub-pages: the apps that asked (paged), and how to connect each family of
 * apps. McpRequests is the prompt that appears, wherever you are in the
 * window, when a new app asks.
 */
import { useContext, useEffect, useId, useRef, useState } from 'react';
import { bridge } from '@/bridge';
import type { McpClient } from '@/bridge/types';
import { setupGroups, type SetupGroup, type SetupGroupId, type SetupOption } from '@/lib/mcp-setup';
import { Button } from '@ui/components/button';
import { cn } from '@ui/components/cn';
import { Dialog } from '@ui/components/dialog';
import { FrameLayer } from '@ui/components/pixel';
import { SegmentedControl } from '@ui/components/segmented-control';
import { Switch } from '@ui/components/switch';
import { PixelIcon, type IconName } from '@ui/icons/PixelIcon';
import { MainContext } from '../context';
import { CopyButton, LinkButton, MarkNote, Panel, RadioCards, copyText } from '../kit';
import { Pager, SettingsPageBody, useFitCount, usePaging } from '../pages';
import { pageTitleId } from '../routes';
import { RunsWhere } from '../runs-where';
import { ChromePanel, ConnectClientsPanel } from './connect-clients';
import { FLOW, APP } from './flow';
import { answerClient, forgetClient, useMcpClients, useMcpPermission, whenText } from './mcp';
import { PERMISSION_INFO, PermissionLine, PermissionPicker } from './permission';

const STATUS: Record<McpClient['status'], { word: string; icon: IconName }> = {
  waiting: { word: 'Waiting for you', icon: 'help' },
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
      main?.notify({ kind: allow ? 'success' : 'info', title: allow ? `${asking.name} can use ${FLOW}` : `${asking.name} was not allowed` });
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
    <li className="flex h-[76px] items-center justify-between gap-x-4 border-b border-rule last:border-b-0">
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <p className="flex min-w-0 items-baseline gap-x-2">
          <span className="truncate font-pixel text-px-1 text-ink">{client.name}</span>
          {client.version && <span className="shrink-0 text-[13px] leading-5 text-ink-muted">{client.version}</span>}
        </p>
        <p className="flex min-w-0 items-center gap-1.5 text-[13px] leading-5 text-ink">
          <PixelIcon name={status.icon} className="shrink-0" />
          <span className="truncate">
            {status.word}
            <span className="text-ink-muted">
              . {whenText(client.lastSeen)}, {client.actions} {client.actions === 1 ? 'action' : 'actions'}
            </span>
          </span>
        </p>
      </div>
      <div className="flex shrink-0 items-center gap-2">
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
        <pre aria-label={label} className="max-h-40 overflow-auto px-3 py-2 font-pixel text-px-1 leading-5 text-ink" tabIndex={0}>
          {multiline ? text : <code>{text}</code>}
        </pre>
      </div>
      <CopyButton onCopy={() => copyText(text)} ariaLabel={`Copy: ${label}`} />
    </div>
  );
}

function RecipePanel({ recipe }: { recipe: SetupOption }) {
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

/** FlowShip's own mark for a family of apps. Claude and OpenAI take the ember second tone. */
function GroupMark({ group, className }: { group: SetupGroup; className?: string }) {
  return (
    <PixelIcon
      name={group.icon}
      className={cn('shrink-0', group.icon === 'client-other' ? '[--pixel-icon-2:var(--ink-muted)]' : '[--pixel-icon-2:var(--ember)]', className)}
    />
  );
}

const FIRST_OPTION: Record<SetupGroupId, SetupOption['id']> = { claude: 'claude-code-plugin', openai: 'codex-plugin', other: 'vscode' };

function ConnectPage() {
  const [path, setPath] = useState<string | null>(null);
  const [groupId, setGroupId] = useState<SetupGroupId>('claude');
  const [choice, setChoice] = useState<Record<SetupGroupId, SetupOption['id']>>(FIRST_OPTION);
  const base = useId();
  const cardsId = useId();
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
  if (!path) return <ConnectClientsPanel />;
  const groups = setupGroups(path);
  const group = groups.find((g) => g.id === groupId) ?? groups[0];
  if (!group) return null;
  const option = group.options.find((o) => o.id === choice[group.id]) ?? group.options[0];
  const ids = (id: string) => ({ tab: `${base}-tab-${id}`, panel: `${base}-panel-${id}` });
  return (
    <div className="flex flex-col gap-3">
      <ConnectClientsPanel />
      <ChromePanel />
      <p className="text-[13px] leading-5 text-ink-muted">Or set up an app by hand, or connect one that is not above.</p>
      <span id={cardsId} className="sr-only">
        Which app
      </span>
      <RadioCards<SetupGroupId>
        aria-labelledby={cardsId}
        className="grid grid-cols-3"
        value={group.id}
        onValueChange={setGroupId}
        options={groups.map((g) => ({
          value: g.id,
          label: (
            <span className="flex items-center gap-2">
              <GroupMark group={g} />
              {g.title}
            </span>
          ),
          description: <span className="hidden @xl:inline">{g.line}</span>,
        }))}
      />
      <Panel tone="quiet" className="flex flex-col gap-3 px-4 py-3">
        <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
          <p className="flex min-w-0 items-center gap-2 text-[13px] leading-5 text-ink-muted">
            <GroupMark group={group} />
            <span className="min-w-0">{group.line}</span>
          </p>
          {group.options.length > 1 && (
            <SegmentedControl<SetupOption['id']>
              kind="tabs"
              size="sm"
              aria-label={`Ways to connect ${group.title}`}
              value={option?.id}
              onValueChange={(id) => setChoice((c) => ({ ...c, [group.id]: id }))}
              options={group.options.map((o) => ({ value: o.id, label: o.short, id: ids(o.id).tab, controls: ids(o.id).panel }))}
            />
          )}
        </div>
        {option && (
          <div role="tabpanel" id={ids(option.id).panel} aria-labelledby={ids(option.id).tab}>
            <RecipePanel recipe={option} />
          </div>
        )}
      </Panel>
    </div>
  );
}

/* ---------------------------------------------------------- the section */

/** Where the Other agents pages run, after the Rules and access heading. */
export function OtherAgentsMarker() {
  return <RunsWhere where="cloud" what={`what ${FLOW} sees goes to the other agent's provider`} />;
}

/** A row that opens a sub-page of Other agents: icon, name, one line, and a chevron. */
function SubPageRow({ icon, label, line, onOpen }: { icon: IconName; label: string; line: string; onOpen: () => void }) {
  return (
    <button
      type="button"
      onClick={onOpen}
      className="group/sub relative isolate flex w-full cursor-pointer items-start gap-3 px-3 py-2.5 text-left active:translate-y-px"
    >
      <FrameLayer className="[--frame-color:transparent] [--frame-fill:transparent] group-hover/sub:[--frame-color:var(--rule)] group-hover/sub:[--frame-fill:var(--paper)] group-focus-visible/sub:[--frame-color:var(--ink)]" />
      <PixelIcon name={icon} className="mt-[3px] shrink-0 text-ink" />
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="font-pixel text-px-1 text-ink">{label}</span>
        <span className="text-[13px] leading-5 text-ink-muted">{line}</span>
      </span>
      <PixelIcon name="chevron-right" className="mt-[3px] shrink-0 text-ink-muted group-hover/sub:text-ink" />
    </button>
  );
}

/** The way back from a sub-page to Other agents. */
function BackToOtherAgents() {
  const main = useContext(MainContext);
  return (
    <p className="flex items-center gap-1 text-[13px] leading-5">
      <PixelIcon name="chevron-left" className="shrink-0 text-ink-muted" />
      <LinkButton onClick={() => main?.go('settings', { section: 'access', page: 'other-agents', focus: true })}>Other agents</LinkButton>
    </p>
  );
}

function ConnectionPage() {
  const main = useContext(MainContext);
  const clients = useMcpClients();
  const settings = main?.settings;
  const enabled = settings?.mcpEnabled ?? false;
  const permission = useMcpPermission();
  const lineId = useId();
  return (
    <div className="flex flex-col gap-4">
      <Panel tone="quiet" className="px-4 py-4">
        <Switch
          checked={enabled}
          disabled={!settings}
          onCheckedChange={(mcpEnabled) => void main?.updateSettings({ mcpEnabled })}
          label={`Let other agents use ${FLOW}`}
          description={`Apps like Claude Code and Codex can see your screen and press and type through ${FLOW}. Risky actions wait for your OK, payments always do, passwords are never typed, and Esc stops them.`}
        />
      </Panel>
      {enabled && (
        <Panel tone="quiet" className="flex flex-col gap-3 px-4 py-4">
          <PermissionPicker permission={permission} subject="clients" label="When they pause" describedBy={lineId} className="justify-between" />
          <PermissionLine mode={permission.mode} subject="clients" id={lineId} />
          {permission.mode === 'custom' && (
            <p className="text-[13px] leading-5 text-ink-muted">
              Custom uses the same rules as {FLOW}&apos;s own plans.{' '}
              <LinkButton onClick={() => main?.go('settings', { section: 'access', page: 'rules', focus: true })}>Edit the rules</LinkButton>
            </p>
          )}
        </Panel>
      )}
      <Panel tone="quiet" className="flex flex-col gap-1 p-1">
        <SubPageRow
          icon="app-window"
          label="Apps that asked"
          line={clients.length === 0 ? 'None yet. Allow, deny or forget each app.' : `${clients.length} ${clients.length === 1 ? 'app' : 'apps'}. Allow, deny or forget each one.`}
          onOpen={() => main?.go('settings', { section: 'access', page: 'apps', focus: true })}
        />
        <SubPageRow
          icon="terminal"
          label="Connect an app"
          line="Set up Claude Code, Codex, Claude Desktop and more."
          onOpen={() => main?.go('settings', { section: 'access', page: 'connect', focus: true })}
        />
      </Panel>
    </div>
  );
}

function AppsPage() {
  const main = useContext(MainContext);
  const clients = useMcpClients();
  const listRef = useRef<HTMLUListElement | null>(null);
  const perPage = useFitCount(listRef, { row: 76, reserve: 72 });
  const paging = usePaging(clients, perPage);
  return (
    <div className="flex flex-col gap-3">
      {clients.length === 0 && (
        <p className="text-[14px] leading-6 text-ink-muted">
          No app has asked yet. A connected app asks here before its first action.{' '}
          <LinkButton onClick={() => main?.go('settings', { section: 'access', page: 'connect' })}>Connect an app</LinkButton>
        </p>
      )}
      <ul ref={listRef} aria-labelledby={pageTitleId('apps')} className="flex flex-col">
        {paging.items.map((client) => (
          <ClientRow key={client.id} client={client} />
        ))}
      </ul>
      <Pager page={paging.page} pageCount={paging.pageCount} onPage={paging.setPage} label="Apps that asked" />
    </div>
  );
}

/** The note on a sub-page while other agents are off, with a way to turn them on. */
function OffNote() {
  const main = useContext(MainContext);
  if (main?.settings?.mcpEnabled ?? false) return null;
  return (
    <div className="flex flex-wrap items-center gap-3">
      <MarkNote>Other agents are off, so connected apps cannot use {FLOW}.</MarkNote>
      <Button size="sm" onClick={() => void main?.updateSettings({ mcpEnabled: true })}>
        Turn on
      </Button>
    </div>
  );
}

/** Rules and access > Other agents, and its two sub-pages (`page`: other-agents, apps, connect). */
export function OtherAgentsSection({ page = 'other-agents' }: { page?: string } = {}) {
  if (page === 'apps' || page === 'connect') {
    return (
      <SettingsPageBody titleId={pageTitleId(page)} title={page === 'apps' ? 'Apps that asked' : 'Connect an app'}>
        <BackToOtherAgents />
        <OffNote />
        {page === 'apps' ? <AppsPage /> : <ConnectPage />}
      </SettingsPageBody>
    );
  }
  return (
    <SettingsPageBody titleId={pageTitleId('other-agents')} title="Other agents">
      <ConnectionPage />
    </SettingsPageBody>
  );
}
