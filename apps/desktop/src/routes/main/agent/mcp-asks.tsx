/*
 * Actions other agents ask Flow to take that pause for your OK (decision D72).
 * The native server sends each one as a one-step plan whose id starts with
 * "mcp-" (approval_plan in src-tauri/src/mcp/mod.rs; the client's name is in
 * `model`), answered with bridge.agent.approve or deny. They queue here and are
 * asked one at a time, from any screen: "<client> wants to <step>", with the
 * reason and the app, Allow once and Don't allow (focus starts on Don't allow,
 * Esc means Don't allow), and how long until it stops waiting. A plan that
 * settles elsewhere (answered, expired, stopped) leaves the queue on its own.
 */
import { useContext, useEffect, useId, useRef, useState } from 'react';
import { bridge } from '@/bridge';
import type { AgentPlan } from '@/bridge/types';
import { Button } from '@ui/components/button';
import { Dialog } from '@ui/components/dialog';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { MainContext } from '../context';
import { APP, FLOW } from './flow';
import { mcpClients } from './mcp';
import { errorText } from './panel';
import { RISK_WORD } from './risk';
import { createStore, useStore } from './store';
import { refreshAgentLog } from './use-agent';

/** How long the native server waits for an answer (APPROVAL_WAIT in mcp/server.rs). */
const WAIT_MS = 120_000;

interface Ask {
  plan: AgentPlan;
  /** When this window first saw it, if the plan's own time is unreadable. */
  seenAt: number;
}

// Kept across hot reloads in the dev server: a question dropped there could not be asked again
// (there is no call that lists them), and the action would time out unanswered.
const asks = createStore<Ask[]>((import.meta.hot?.data?.asks as Ask[] | undefined) ?? []);

export const isMcpPlan = (plan: Pick<AgentPlan, 'id'>) => plan.id.startsWith('mcp-');

const unlisten = bridge.on('agent-plan', (plan) => {
  if (!isMcpPlan(plan)) return;
  const waiting = plan.steps.some((s) => s.status === 'waiting-approval');
  asks.set((list) => {
    const rest = list.filter((a) => a.plan.id !== plan.id);
    if (!waiting) return rest;
    const before = list.find((a) => a.plan.id === plan.id);
    return [...rest, { plan: { ...plan, steps: plan.steps.map((s) => ({ ...s })) }, seenAt: before?.seenAt ?? Date.now() }];
  });
});
import.meta.hot?.dispose((data: { asks?: Ask[] }) => {
  unlisten();
  data.asks = asks.get();
});

/** "Press "Export" in Preview" becomes the action and the app. */
function splitTitle(title: string): { action: string; app: string | null } {
  const m = /^(.*)\s+in\s+([^"]+)$/.exec(title.trim());
  return m?.[1] && m[2] ? { action: m[1], app: m[2].trim() } : { action: title, app: null };
}

const lowerFirst = (t: string) => t.charAt(0).toLowerCase() + t.slice(1);

function useSecondsLeft(expiresAt: number): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [expiresAt]);
  return Math.max(0, Math.ceil((expiresAt - now) / 1000));
}

function Countdown({ expiresAt }: { expiresAt: number }) {
  const left = useSecondsLeft(expiresAt);
  const text = left === 0 ? 'Time is up. It stops waiting now.' : `It stops waiting in ${Math.floor(left / 60)}:${String(left % 60).padStart(2, '0')}.`;
  return (
    <p className="flex items-center gap-2 text-[13px] leading-5 text-ink-muted">
      <PixelIcon name="clock" className="shrink-0" />
      {/* The ticking time is for sight; the description says "2 minutes" once for screen readers. */}
      <span aria-hidden>{text}</span>
    </p>
  );
}

export function McpAsks() {
  const main = useContext(MainContext);
  const queue = useStore(asks);
  const clients = useStore(mcpClients);
  // A new app asking to connect is answered first (McpRequests shows that one).
  const connecting = (main?.settings?.mcpEnabled ?? false) && clients.some((c) => c.status === 'waiting');
  const current = connecting ? undefined : queue[0];
  const titleId = useId();
  const bodyId = useId();
  const denyRef = useRef<HTMLButtonElement | null>(null);
  const [busy, setBusy] = useState(false);

  // A notice once per request when the window is in the background.
  const noticed = useRef(new Set<string>());
  const currentId = current?.plan.id;
  useEffect(() => {
    if (!current || !currentId || noticed.current.has(currentId)) return;
    noticed.current.add(currentId);
    const step = current.plan.steps[0];
    if (step && (document.hidden || !document.hasFocus()))
      main?.notify({ kind: 'warning', title: `${current.plan.model} wants to ${lowerFirst(step.title)}`, message: `Open ${APP} to allow it once or not.` });
    // `current` changes identity with every event; the id is what matters here.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [currentId, main]);

  if (!current) return null;
  const { plan } = current;
  const step = plan.steps.find((s) => s.status === 'waiting-approval') ?? plan.steps[0];
  if (!step) return null;
  const client = plan.model || 'Another agent';
  const { action, app } = splitTitle(step.title);
  const made = Date.parse(plan.createdAt);
  const expiresAt = (Number.isNaN(made) ? current.seenAt : made) + WAIT_MS;
  const more = queue.length - 1;

  const answer = async (allow: boolean) => {
    setBusy(true);
    try {
      if (allow) await bridge.agent.approve(plan.id, step.id);
      else await bridge.agent.deny(plan.id, step.id);
      asks.set((list) => list.filter((a) => a.plan.id !== plan.id));
      main?.notify({
        kind: allow ? 'success' : 'info',
        title: allow ? `${client} can ${lowerFirst(action)}` : `${client} will not ${lowerFirst(action)}`,
        message: allow ? 'Allowed once. It asks again next time.' : `You said no. ${client} is told.`,
      });
    } catch (e) {
      // Usually: it stopped waiting before the answer arrived. Say so, and move on to the next one.
      asks.set((list) => list.filter((a) => a.plan.id !== plan.id));
      main?.notify({ kind: 'warning', title: `${client}'s request is no longer waiting`, message: errorText(e) });
    } finally {
      setBusy(false);
      refreshAgentLog();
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
      className="w-[min(540px,100%)]"
    >
      <div className="flex flex-col gap-4 p-5">
        <h2 id={titleId} className="flex items-start gap-2 font-display text-disp-1 text-ink">
          <PixelIcon name="link" className="mt-0.5 shrink-0" />
          <span>
            {client} wants to {lowerFirst(action)}
            {app ? ` in ${app}` : ''}
          </span>
        </h2>
        <div id={bodyId} className="flex flex-col gap-3 text-[14px] leading-5 text-ink">
          {step.reason && <p>{step.reason}</p>}
          <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1 text-[13px] leading-5">
            {app && (
              <>
                <dt className="font-pixel text-px-1 text-ink-muted">App</dt>
                <dd className="text-ink">{app}</dd>
              </>
            )}
            <dt className="font-pixel text-px-1 text-ink-muted">Asked by</dt>
            <dd className="text-ink">{client}, through {FLOW}</dd>
            <dt className="font-pixel text-px-1 text-ink-muted">Kind</dt>
            <dd className="text-ink">
              {RISK_WORD[step.risk]}, <span className="font-pixel text-px-1">{step.tool}</span>
            </dd>
          </dl>
          <span className="sr-only">If you do not answer within 2 minutes, it stops waiting and nothing happens.</span>
          <Countdown expiresAt={expiresAt} />
          {more > 0 && (
            <p className="text-[13px] leading-5 text-ink-muted">
              {more} more {more === 1 ? 'request is' : 'requests are'} waiting after this one.
            </p>
          )}
        </div>
        <div className="flex flex-wrap justify-end gap-2 pt-1">
          <Button ref={denyRef} variant="ghost" disabled={busy} onClick={() => void answer(false)}>
            Don&apos;t allow
          </Button>
          <Button variant="primary" loading={busy} onClick={() => void answer(true)}>
            Allow once
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
