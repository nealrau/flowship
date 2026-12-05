/*
 * One-click connect (idea 13): Claude Code, Claude Desktop, and Codex, each with
 * a Connect button. The click sets the app up and turns on "Let other agents
 * use Flow"; no command to copy. Before the click, each row says what it will
 * do: the program it may run and the file it edits. A flow entry the person set
 * up by hand is never changed by Connect: the row says "Already set up by you",
 * and Replace is a separate button that says what it does. The list is
 * presentational (ConnectClients) so it renders the same in a test;
 * ConnectClientsPanel holds the state.
 */
import { PREMIUM_ROUTE } from '@/lib/model-names';
import { useCallback, useContext, useEffect, useState } from 'react';
import { bridge } from '@/bridge';
import type { ChromeStatus, McpClientId, McpConnection } from '@/bridge/areas/browser';
import { CLIENT_LINE, CLIENT_MARK, connectAndEnable } from '@/lib/mcp-connect';
import { Button } from '@ui/components/button';
import { Switch } from '@ui/components/switch';
import { PixelIcon } from '@ui/icons/PixelIcon';
import { MainContext } from '../context';
import { MarkNote, Panel } from '../kit';
import { APP, FLOW } from './flow';

export interface ConnectClientsProps {
  connections: McpConnection[];
  /** The app being connected or disconnected right now. */
  busy?: McpClientId | null;
  /** A sentence about what the last click did or why it failed. */
  notice?: { kind: 'done' | 'error'; text: string } | null;
  onConnect: (client: McpClientId) => void;
  /** Replaces the entry the person set up themselves with FlowShip's; their entry is kept in a copy. */
  onReplace?: (client: McpClientId) => void;
  onDisconnect: (client: McpClientId) => void;
}

export function ConnectClients({ connections, busy = null, notice = null, onConnect, onReplace, onDisconnect }: ConnectClientsProps) {
  return (
    <div className="flex flex-col gap-3">
      <ul aria-label="Apps you can connect with one click" className="flex flex-col">
        {connections.map((c) => (
          <li key={c.client} className="flex min-h-[64px] items-center justify-between gap-x-4 border-b border-rule py-2 last:border-b-0">
            <div className="flex min-w-0 flex-1 items-center gap-3">
              <PixelIcon name={CLIENT_MARK[c.client]} className="shrink-0 [--pixel-icon-2:var(--ember)]" />
              <div className="flex min-w-0 flex-col gap-0.5">
                <p className="truncate font-pixel text-px-1 text-ink">{c.title}</p>
                <p className="flex min-w-0 items-center gap-1.5 text-[13px] leading-5 text-ink">
                  {c.connected && <PixelIcon name="check" className="shrink-0" />}
                  {c.yours && <PixelIcon name="file" className="shrink-0" />}
                  <span className="truncate">
                    {c.connected ? 'Connected' : c.yours ? 'Already set up by you' : 'Not connected'}
                    <span className="text-ink-muted">. {c.connected ? c.message : c.yours ? `${c.title} has a flow entry that you wrote. ${APP} leaves it as it is.` : CLIENT_LINE[c.client]}</span>
                  </span>
                </p>
                {!c.connected && <p className="text-[13px] leading-5 text-ink-muted">{c.willDo}</p>}
                {c.yours && (
                  <p className="text-[13px] leading-5 text-ink-muted">
                    Replace swaps your entry for {APP}&apos;s. Your entry is kept in a copy of the file, and Disconnect puts it back.
                  </p>
                )}
              </div>
            </div>
            <div className="flex shrink-0 items-center gap-2">
              {c.connected ? (
                <Button size="sm" variant="ghost" loading={busy === c.client} disabled={busy !== null} onClick={() => onDisconnect(c.client)} aria-label={`Disconnect ${c.title}`}>
                  Disconnect
                </Button>
              ) : c.yours ? (
                <Button
                  size="sm"
                  loading={busy === c.client}
                  disabled={busy !== null || !onReplace}
                  onClick={() => onReplace?.(c.client)}
                  aria-label={`Replace your own flow entry in ${c.title} with ${APP}'s`}
                >
                  Replace with {APP}&apos;s
                </Button>
              ) : (
                <Button size="sm" variant="primary" loading={busy === c.client} disabled={busy !== null} onClick={() => onConnect(c.client)} aria-label={`Connect ${c.title}`}>
                  Connect
                </Button>
              )}
            </div>
          </li>
        ))}
      </ul>
      {notice && (notice.kind === 'error' ? <MarkNote>{notice.text}</MarkNote> : <p className="text-[13px] leading-5 text-ink-muted">{notice.text}</p>)}
    </div>
  );
}

/** The state around the list: what each app has, and the click. */
export function ConnectClientsPanel() {
  const main = useContext(MainContext);
  const [connections, setConnections] = useState<McpConnection[] | null>(null);
  const [busy, setBusy] = useState<McpClientId | null>(null);
  const [notice, setNotice] = useState<ConnectClientsProps['notice']>(null);

  useEffect(() => {
    let live = true;
    bridge.browser
      .connections()
      .then((list) => live && setConnections(list))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);

  const replace = useCallback((next: McpConnection) => setConnections((list) => list?.map((c) => (c.client === next.client ? next : c)) ?? null), []);

  /** A plain click connects; `replacing` is the separate Replace click for an entry the person made. */
  const onConnect = async (client: McpClientId, replacing = false) => {
    setBusy(client);
    setNotice(null);
    try {
      const result = await connectAndEnable(
        client,
        {
          connect: bridge.browser.connectClient,
          disconnect: bridge.browser.disconnectClient,
          enable: async () => {
            if (!main?.settings?.mcpEnabled) await main?.updateSettings({ mcpEnabled: true });
          },
        },
        replacing,
      );
      replace(result);
      setNotice({ kind: result.connected || result.yours ? 'done' : 'error', text: result.connected ? `${result.message} ${FLOW} is on for other agents.` : result.message });
    } catch (e) {
      setNotice({ kind: 'error', text: e instanceof Error ? e.message : String(e) });
    } finally {
      setBusy(null);
    }
  };

  const onDisconnect = async (client: McpClientId) => {
    setBusy(client);
    setNotice(null);
    try {
      const result = await bridge.browser.disconnectClient(client);
      replace(result);
      setNotice({ kind: 'done', text: result.message });
    } catch (e) {
      setNotice({ kind: 'error', text: e instanceof Error ? e.message : String(e) });
    } finally {
      setBusy(null);
    }
  };

  if (!connections) return null;
  return (
    <Panel tone="quiet" className="flex flex-col gap-2 px-4 py-3">
      <p className="text-[13px] leading-5 text-ink-muted">
        One click sets the app up and turns on &quot;Let other agents use {FLOW}&quot;. {APP} changes only its own entry, and leaves one you wrote yourself as it is.
      </p>
      <ConnectClients connections={connections} busy={busy} notice={notice} onConnect={(c) => void onConnect(c)} onReplace={(c) => void onConnect(c, true)} onDisconnect={(c) => void onDisconnect(c)} />
    </Panel>
  );
}

/* ---------------------------------------------------------------- Chrome */

export interface ChromeCardProps {
  status: ChromeStatus;
  busy?: boolean;
  error?: string | null;
  onConnect: () => void;
  onDisconnect: () => void;
  onAllowUnpacked?: (allow: boolean) => void;
}

/** Chrome: FlowShip's own extension, so Flow can work in your tabs, in the background in Ghost mode. */
export function ChromeCard({ status, busy = false, error = null, onConnect, onDisconnect, onAllowUnpacked }: ChromeCardProps) {
  const state = status.connected ? 'Connected' : status.enabled ? 'Waiting for the extension' : 'Not connected';
  return (
    <div className="flex flex-col gap-2">
      <div className="flex min-h-[64px] items-center justify-between gap-x-4 py-2">
        <div className="flex min-w-0 flex-1 items-center gap-3">
          <PixelIcon name="client-other" className="shrink-0" />
          <div className="flex min-w-0 flex-col gap-0.5">
            <p className="truncate font-pixel text-px-1 text-ink">Chrome</p>
            <p className="flex min-w-0 items-center gap-1.5 text-[13px] leading-5 text-ink">
              {status.connected && <PixelIcon name="check" className="shrink-0" />}
              <span className="truncate">
                {state}
                <span className="text-ink-muted">. {status.message}</span>
              </span>
            </p>
          </div>
        </div>
        <div className="shrink-0">
          {status.enabled ? (
            <Button size="sm" variant="ghost" loading={busy} disabled={busy} onClick={onDisconnect} aria-label="Disconnect Chrome">
              Disconnect
            </Button>
          ) : (
            <Button size="sm" variant="primary" loading={busy} disabled={busy || !status.chromeInstalled} onClick={onConnect} aria-label="Connect Chrome">
              Connect Chrome
            </Button>
          )}
        </div>
      </div>
      {status.enabled && !status.connected && (
        <p className="text-[13px] leading-5 text-ink-muted">
          {status.storeUrl ? (
            <>
              Add the {FLOW} extension to Chrome from <span className="font-pixel text-px-1 text-ink [overflow-wrap:anywhere]">{status.storeUrl}</span>, then click its icon and choose Allow on all sites.
            </>
          ) : (
            <>The {FLOW} extension is not in the Chrome Web Store yet.</>
          )}
        </p>
      )}
      {status.unpackedOnly && (
        <p className="text-[13px] leading-5 text-ink-muted">
          Until it is, Chrome can connect only an unpacked copy that a developer loads from the extensions folder. Anyone can make a copy that Chrome treats as the same extension, because its key is public in the {APP}{' '}
          repository, so connect Chrome only while you are testing, and choose Disconnect when you are done.
        </p>
      )}
      {!status.unpackedOnly && onAllowUnpacked && (
        <Switch
          checked={status.allowUnpacked}
          disabled={busy}
          onCheckedChange={onAllowUnpacked}
          label="Also allow the developer copy"
          description="For people who build the extension themselves. Leave it off: anyone can make a copy that Chrome treats as the developer copy."
        />
      )}
      {!status.chromeInstalled && <p className="text-[13px] leading-5 text-ink-muted">Chrome is not in your Applications folder.</p>}
      {error && <MarkNote>{error}</MarkNote>}
    </div>
  );
}

/** The state around the Chrome card. */
export function ChromePanel() {
  const [status, setStatus] = useState<ChromeStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    const load = () =>
      bridge.browser
        .chromeStatus()
        .then((s) => live && setStatus(s))
        .catch(() => {});
    void load();
    // The extension connects on its own once Chrome is open; keep the line current while this page is up.
    const timer = setInterval(() => void load(), 4000);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, []);

  const run = async (task: () => Promise<ChromeStatus>) => {
    setBusy(true);
    setError(null);
    try {
      setStatus(await task());
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  if (!status) return null;
  return (
    <Panel tone="quiet" className="flex flex-col gap-2 px-4 py-3">
      <p className="text-[13px] leading-5 text-ink-muted">
        {FLOW} can work in Chrome with its extension, in a background tab in Ghost mode. The extension itself talks only to {APP} on this Mac and makes no network requests. When {FLOW} works on a page, the page&apos;s text goes to {APP}, and {APP} sends it on to
        the AI model you chose: your own provider key&apos;s, or Premium&apos;s. Password fields are never read. {PREMIUM_ROUTE}
      </p>
      <ChromeCard status={status} busy={busy} error={error} onConnect={() => void run(bridge.browser.chromeConnect)} onDisconnect={() => void run(bridge.browser.chromeDisconnect)} onAllowUnpacked={(allow) => void run(() => bridge.browser.chromeAllowUnpacked(allow))} />
    </Panel>
  );
}
