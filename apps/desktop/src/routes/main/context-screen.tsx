/*
 * What Flow knows (D83): names and words from this Mac, so dictation spells
 * them right and Agent knows what a request is about without being told which
 * app, site, or key to use. Nothing is read until the user allows it, and
 * they choose the sources first. Once allowed, the names page to fit the
 * window, filtered by kind; Sources opens in a dialog, so the page never
 * scrolls. Shown in Scribe (its own view) and in Agent (a page).
 */
import {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";
import { Button } from "@ui/components/button";
import { Dialog } from "@ui/components/dialog";
import { Input } from "@ui/components/input";
import { SegmentedControl } from "@ui/components/segmented-control";
import { Switch } from "@ui/components/switch";
import { PixelIcon, type IconName } from "@ui/icons/PixelIcon";
import { bridge } from "@/bridge";
import type {
  ContextSettings,
  ContextSource,
  ContextStatus,
  KnownEntry,
  KnownKind,
  KnownPage,
} from "@/bridge/types";
import { useMain } from "./context";
import { formatAgo, plural } from "./format";
import { Note, Panel, Rule, Screen, ScreenHeader } from "./kit";
import { Pager, useFitCount } from "./pages";
import { RunsWhere } from "./runs-where";
import { DataMapDialog } from "./context-data-map";

/* ------------------------------------------------------------ sources */

interface SourceInfo {
  key: ContextSource;
  label: string;
  icon: IconName;
  description: string;
}

/** Windows has no system prompt for contacts or browser history, so FlowShip asks itself (idea 9). */
const WINDOWS = typeof navigator !== 'undefined' && /Windows/.test(navigator.userAgent);

const SOURCES: readonly SourceInfo[] = [
  {
    key: 'contacts',
    label: 'People',
    icon: 'user',
    description: WINDOWS ? 'Names in your Windows Contacts folder. FlowShip asks you first.' : 'Names in Contacts. macOS asks you first.',
  },
  { key: 'apps', label: 'Apps', icon: 'app-window', description: WINDOWS ? 'The names of the apps on this PC.' : 'The names of the apps on this Mac.' },
  { key: 'folders', label: 'Folders', icon: 'folder', description: 'Folder names, and names in file names, in Desktop, Documents, Downloads, and project folders. Never what is inside a file.' },
  {
    key: 'browser',
    label: 'Sites',
    icon: 'globe',
    description: WINDOWS
      ? 'Site names from your browser history. FlowShip asks you first. Only the name and address are kept.'
      : 'Site names from your browser history. Only the name and address are kept.',
  },
  { key: 'dictation', label: 'While you dictate', icon: 'mic', description: 'The app and site you dictate in, names on screen that you say, and spellings you fix just after.' },
  { key: 'tasks', label: 'Your requests', icon: 'agent', description: 'Names your Agent requests mention, so the ones you use come first.' },
];

const KINDS: readonly { kind: KnownKind; label: string; icon: IconName }[] = [
  { kind: "person", label: "People", icon: "user" },
  { kind: "app", label: "Apps", icon: "app-window" },
  { kind: "site", label: "Sites", icon: "globe" },
  { kind: "place", label: "Folders", icon: "folder" },
  { kind: "word", label: "Words", icon: "dictionary" },
];

const FROM: Record<ContextSource, string> = {
  contacts: "from Contacts",
  apps: "on this Mac",
  folders: "on this Mac",
  browser: "from your browser history",
  dictation: "learned while you dictated",
  tasks: "from your requests",
};

/** One line on what a name is and where Flow got it. */
function describe(e: KnownEntry): string {
  const from = FROM[e.source];
  switch (e.kind) {
    case "person":
      return e.detail ? `Person, ${e.detail}, ${from}` : `Person ${from}`;
    case "app":
      return e.source === "apps" ? "App on this Mac" : `App, ${from}`;
    case "site": {
      const host = e.detail?.replace(/^https?:\/\//, "").replace(/^www\./, "");
      return (
        [host ? `Site, ${host}` : "Site", e.app ? `in ${e.app}` : null]
          .filter(Boolean)
          .join(" ") + (e.source === "browser" ? "" : `, ${from}`)
      );
    }
    case "place":
      return e.detail ? `Folder, ${e.detail}` : "Folder";
    default:
      return e.source === "contacts" ? "Company from Contacts" : `Name ${from}`;
  }
}

/* ------------------------------------------------------------ status */

function useContextStatus(): ContextStatus | null {
  const [status, setStatus] = useState<ContextStatus | null>(null);
  useEffect(() => {
    let live = true;
    void bridge.context.status().then((s) => live && setStatus(s));
    const off = bridge.on("context-status", (s) => setStatus(s));
    return () => {
      live = false;
      off();
    };
  }, []);
  return status;
}

/* ------------------------------------------------------------ allow */

function AllowPanel({
  context,
  onAllow,
  onNotNow,
}: {
  context: ContextSettings;
  onAllow: (chosen: ContextSettings) => void;
  onNotNow: () => void;
}) {
  const [chosen, setChosen] = useState<ContextSettings>(context);
  const titleId = useId();
  const none = SOURCES.every((s) => !chosen[s.key]);
  return (
    <Panel className="p-5">
      <section aria-labelledby={titleId} className="flex flex-col gap-3">
        <h2 id={titleId} className="font-display text-disp-1 text-ink">
          Let Flow learn from this Mac
        </h2>
        <ul className="grid gap-x-6 gap-y-2 @2xl:grid-cols-2">
          {SOURCES.map((s) => (
            <li key={s.key} className="flex items-start gap-3">
              <PixelIcon
                name={s.icon}
                className="mt-[3px] shrink-0 text-ink-muted"
              />
              <Switch
                size="sm"
                label={s.label}
                description={s.description}
                checked={chosen[s.key]}
                onCheckedChange={(on) =>
                  setChosen((c) => ({ ...c, [s.key]: on }))
                }
              />
            </li>
          ))}
        </ul>
        <div className="flex flex-wrap items-center gap-2 pt-1">
          <Button
            variant="primary"
            icon={<PixelIcon name="check" />}
            disabled={none}
            onClick={() => onAllow({ ...chosen, allowed: true, asked: true })}
          >
            Allow
          </Button>
          {!context.asked && <Button onClick={onNotNow}>Not now</Button>}
        </div>
        <Note icon="lock">
          Everything stays on this Mac. When a task runs on your API key, only
          the names that task mentions go with it.
        </Note>
      </section>
    </Panel>
  );
}

/* ------------------------------------------------------------ sources dialog */

function SourcesDialog({
  open,
  onOpenChange,
  origin,
  context,
  total,
  onChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  origin: RefObject<HTMLElement | null>;
  context: ContextSettings;
  total: number;
  onChange: (next: ContextSettings) => void;
}) {
  const titleId = useId();
  const [confirming, setConfirming] = useState(false);
  useEffect(() => {
    if (!open) setConfirming(false);
  }, [open]);
  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      aria-labelledby={titleId}
      origin={origin}
      className="w-[min(560px,100%)]"
    >
      <div className="flex flex-col gap-4 p-5">
        <h2 id={titleId} className="font-display text-disp-1 text-ink">
          Sources
        </h2>
        <p className="text-[14px] leading-6 text-ink-muted">
          Turning a source off forgets the names it found.
        </p>
        <ul className="flex flex-col gap-3">
          {SOURCES.map((s) => (
            <li key={s.key} className="flex items-start gap-3">
              <PixelIcon
                name={s.icon}
                className="mt-[3px] shrink-0 text-ink-muted"
              />
              <Switch
                size="sm"
                label={s.label}
                description={s.description}
                checked={context[s.key]}
                onCheckedChange={(on) => onChange({ ...context, [s.key]: on })}
              />
            </li>
          ))}
        </ul>
        <Rule />
        <div className="flex flex-wrap items-center justify-between gap-3">
          <p className="min-w-0 flex-1 text-[13px] leading-5 text-ink-muted">
            {confirming
              ? `Flow forgets ${plural(total, "name")} and reads nothing more until you allow it again.`
              : "Stop learning and forget everything Flow learned."}
          </p>
          {confirming ? (
            <div className="flex gap-2">
              <Button onClick={() => setConfirming(false)}>Keep</Button>
              <Button
                variant="danger"
                icon={<PixelIcon name="trash" />}
                onClick={() => {
                  onChange({ ...context, allowed: false });
                  onOpenChange(false);
                }}
              >
                Forget everything
              </Button>
            </div>
          ) : (
            <Button variant="danger" onClick={() => setConfirming(true)}>
              Stop and forget
            </Button>
          )}
        </div>
      </div>
    </Dialog>
  );
}

/* ------------------------------------------------------------ list */

type Filter = "all" | KnownKind;

function KnownList({ status }: { status: ContextStatus }) {
  const { notify, dismissNotice } = useMain();
  const [filter, setFilter] = useState<Filter>("all");
  const [query, setQuery] = useState("");
  const [page, setPage] = useState(1);
  const [data, setData] = useState<KnownPage>({ items: [], total: 0 });
  const [version, setVersion] = useState(0);
  const listRef = useRef<HTMLUListElement | null>(null);
  const listId = useId();
  const perPage = useFitCount(listRef, { row: 60, reserve: 64, rows: "li" });
  const needle = query.trim();

  // A scan finished or names were removed: read the page again.
  useEffect(() => setVersion((v) => v + 1), [status]);
  useEffect(() => setPage(1), [filter, needle]);
  useEffect(() => {
    let live = true;
    void bridge.context
      .list({
        query: needle || undefined,
        kind: filter === "all" ? undefined : filter,
        offset: (page - 1) * perPage,
        limit: perPage,
      })
      .then((d) => live && setData(d));
    return () => {
      live = false;
    };
  }, [page, perPage, filter, needle, version]);

  const pageCount = Math.max(1, Math.ceil(data.total / Math.max(1, perPage)));
  useEffect(() => {
    if (page > pageCount) setPage(pageCount);
  }, [page, pageCount]);

  const counts = status.counts;
  const options = useMemo(
    () => [
      { value: "all" as Filter, label: `All ${counts.total}` },
      ...KINDS.filter((k) => counts[k.kind] > 0).map((k) => ({
        value: k.kind as Filter,
        label: `${k.label} ${counts[k.kind]}`,
        mark: <PixelIcon name={k.icon} />,
      })),
    ],
    [counts],
  );

  const remove = useCallback(
    async (entry: KnownEntry) => {
      const removed = await bridge.context.remove(entry.id);
      if (!removed) return;
      const id = `known-${entry.id}`;
      notify({
        id,
        kind: "info",
        title: `Removed “${entry.name}”`,
        message: "Flow will not learn it again.",
        action: {
          label: "Undo",
          onAction: () => {
            dismissNotice(id);
            void bridge.context.restore(removed);
          },
        },
      });
    },
    [notify, dismissNotice],
  );

  return (
    <section aria-labelledby={listId} className="flex flex-col gap-3">
      <h2 id={listId} className="sr-only">
        Names Flow knows
      </h2>
      <div className="flex min-h-9 flex-wrap items-center justify-between gap-x-4 gap-y-2">
        <SegmentedControl<Filter>
          kind="tabs"
          size="sm"
          aria-label="Kinds of names"
          value={filter}
          onValueChange={setFilter}
          options={options}
          className="max-w-full flex-wrap"
        />
        {counts.total > 8 && (
          <Input
            type="search"
            aria-label="Filter names"
            placeholder="Filter"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Escape" && query) {
                event.preventDefault();
                setQuery("");
              }
            }}
            leading={<PixelIcon name="search" />}
            wrapperClassName="w-44"
          />
        )}
      </div>
      {/* Always in the page, so the rows that fit are measured from the start. */}
      <ul ref={listRef} aria-labelledby={listId} className="flex flex-col">
        {data.items.map((entry) => (
          <li
            key={entry.id}
            className="flex h-15 items-center justify-between gap-4 border-t border-dotted border-rule first:border-t-transparent"
          >
            <div className="flex min-w-0 items-center gap-3">
              <PixelIcon
                name={
                  KINDS.find((k) => k.kind === entry.kind)?.icon ?? "dictionary"
                }
                className="shrink-0 text-ink-muted"
              />
              <div className="flex min-w-0 flex-col">
                <span className="truncate text-[15px] leading-6 font-medium text-ink">
                  {entry.name}
                </span>
                <span className="truncate text-[13px] leading-5 text-ink-muted">
                  {describe(entry)}
                </span>
              </div>
            </div>
            <Button
              size="sm"
              variant="ghost"
              icon={<PixelIcon name="trash" />}
              aria-label={`Remove ${entry.name}`}
              onClick={() => void remove(entry)}
            >
              Remove
            </Button>
          </li>
        ))}
      </ul>
      {data.total === 0 && (
        <p className="text-[14px] leading-6 text-ink-muted">
          {status.scanning
            ? "Reading this Mac…"
            : needle
              ? `Nothing matches “${needle}”.`
              : "Nothing yet. Flow adds names as it learns them."}
        </p>
      )}
      <Pager
        page={Math.min(page, pageCount)}
        pageCount={pageCount}
        onPage={setPage}
        label="Names"
      />
    </section>
  );
}

/* ------------------------------------------------------------ screen */

/** The page itself, for the Scribe view and the Agent page. */
export function ContextPage() {
  const { settings, updateSettings } = useMain();
  const status = useContextStatus();
  const [sourcesOpen, setSourcesOpen] = useState(false);
  const sourcesButton = useRef<HTMLButtonElement | null>(null);
  const [mapOpen, setMapOpen] = useState(false);
  const mapButton = useRef<HTMLButtonElement | null>(null);
  const context = settings?.context;
  const allowed = context?.allowed ?? false;
  const setContext = (next: ContextSettings) =>
    void updateSettings({ context: next });

  const summary = !status
    ? null
    : status.scanning
      ? "Reading this Mac…"
      : status.lastScan
        ? `${plural(status.counts.total, "name")}, last read ${formatAgo(status.lastScan)}.`
        : `${plural(status.counts.total, "name")} so far.`;

  return (
    <>
      <div className="flex flex-col gap-4">
        <ScreenHeader
          title="What Flow knows"
          marker={<RunsWhere where="local" />}
          className="pb-0"
          actions={
            <>
              <Button
                ref={mapButton}
                size="sm"
                icon={<PixelIcon name="lock" />}
                onClick={() => setMapOpen(true)}
              >
                Where your data is
              </Button>
              {allowed && (
                <>
                  <Button
                    size="sm"
                    icon={<PixelIcon name="refresh" />}
                    loading={status?.scanning}
                    onClick={() => void bridge.context.scan()}
                  >
                    Look again
                  </Button>
                  <Button
                    ref={sourcesButton}
                    size="sm"
                    icon={<PixelIcon name="sliders" />}
                    onClick={() => setSourcesOpen(true)}
                  >
                    Sources
                  </Button>
                </>
              )}
            </>
          }
        >
          <p>
            Names and words from your Mac, so Flow spells them right when you
            dictate and knows what you mean when you ask it to do something.
            {allowed && summary ? ` ${summary}` : ""}
          </p>
        </ScreenHeader>

        {context && !allowed && (
          <AllowPanel
            context={context}
            onAllow={setContext}
            onNotNow={() => setContext({ ...context, asked: true })}
          />
        )}

        {allowed && status && (
          <>
            {status.notes.map((n) => (
              <div
                key={`${n.source}-${n.text}`}
                className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2"
              >
                <Note icon="warning" className="min-w-0 flex-1">
                  {n.text}
                </Note>
                {n.fix && (
                  <Button
                    size="sm"
                    icon={<PixelIcon name="external" />}
                    onClick={() => void bridge.context.openPrivacy(n.fix!)}
                  >
                    {n.fix === "full-disk"
                      ? "Open Full Disk Access"
                      : "Open Contacts settings"}
                  </Button>
                )}
              </div>
            ))}
            <KnownList status={status} />
          </>
        )}
      </div>
      <DataMapDialog
        open={mapOpen}
        onOpenChange={setMapOpen}
        origin={mapButton}
      />
      {context && (
        <SourcesDialog
          open={sourcesOpen}
          onOpenChange={setSourcesOpen}
          origin={sourcesButton}
          context={context}
          total={status?.counts.total ?? 0}
          onChange={setContext}
        />
      )}
    </>
  );
}

export function ContextScreen() {
  return (
    <Screen>
      <div data-page-root>
        <ContextPage />
      </div>
    </Screen>
  );
}

/** Home's one-time question: shown until the user allows learning or says Not now. */
export function LearnNudge() {
  const { settings, updateSettings, go } = useMain();
  const context = settings?.context;
  if (!context || context.allowed || context.asked) return null;
  return (
    <Panel tone="quiet" className="px-4 py-3">
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
        <p className="flex min-w-0 flex-1 items-start gap-2 text-[14px] leading-6 text-ink">
          <PixelIcon name="context" className="mt-[4px] shrink-0" />
          <span>
            Let Flow learn the names on this Mac, so it spells them right and
            knows what you mean.
          </span>
        </p>
        <div className="flex gap-2">
          <Button
            size="sm"
            variant="primary"
            onClick={() => go("context", { focus: true })}
          >
            Choose what Flow learns
          </Button>
          <Button
            size="sm"
            onClick={() =>
              void updateSettings({ context: { ...context, asked: true } })
            }
          >
            Not now
          </Button>
        </div>
      </div>
    </Panel>
  );
}
