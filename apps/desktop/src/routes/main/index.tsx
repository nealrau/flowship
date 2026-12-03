/*
 * The main window: a sidebar (brand, command menu, Scribe / Agent / Code,
 * the mode's navigation, Settings) and a content area on paper. The update
 * button sits in the top right corner once an update is ready; Command K
 * opens the command menu from anywhere; notices stack in the bottom right.
 * Every piece of data comes from the bridge (bridge/mock.ts in the browser).
 */
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { ToastStack, useToasts } from '@ui/components/toast';
import { UpdateButton } from '@ui/components/update-button';
import { modeTabIds } from '@ui/components/segmented-control';
import type { FlowMode } from '@ui/components/pixel';
import { bridge, isNative } from '@/bridge';
import { currentRoute, navigate, useRoute } from '@/lib/router';
import { useDictationLive, useSystemInfo, useUpdates } from '@/lib/use-bridge';
import { SpeechBubble } from '@/components/speech-bubble';
import { AgentScreen } from './agent-screen';
import { McpRequests } from './agent/other-agents';
import { McpAsks } from './agent/mcp-asks';
import { AgentOverlay } from '@/components/agent-overlay';
import { CodeScreen } from './code-screen';
import { brand } from './brand';
import { CommandMenu, type MenuCommand } from './command-menu';
import { DICTIONARY_CHANGED, MainContext, type GoOptions, type MainContextValue, type NavRequest, type Notice } from './context';
import { deviceWord, pushKeyCaps } from './format';
import { HomeScreen } from './home-screen';
import { HistoryScreen } from './history-screen';
import { DictionaryScreen } from './dictionary-screen';
import { SnippetsScreen } from './snippets-screen';
import { SmartModeScreen } from './smart-mode-screen';
import { SettingsScreen } from './settings-screen';
import { MODE_ID_PREFIX, Sidebar } from './sidebar';
import { UpdateDialog } from './update-dialog';
import { useMainSettings } from './use-main-settings';
import {
  SCRIBE_VIEWS,
  SETTINGS_SECTIONS,
  VIEWS,
  isScribeView,
  modeOf,
  parseLocation,
  routeFor,
  type ScribeView,
  type SettingsSection,
  type View,
} from './routes';

const SECTION_COMMAND_LABEL: Record<SettingsSection, string> = {
  keyboard: 'Keyboard settings',
  sound: 'Sound settings',
  bubble: 'Speech bubble settings',
  cleanup: 'Cleanup settings',
  language: 'Language settings',
  speech: 'Speech engine and models',
  polish: 'Polish model',
  history: 'History retention',
  appearance: 'Theme and launch at login',
  updates: 'Updates and channel',
  privacy: 'Privacy and network',
  agent: 'Agent: Watch or Ninja',
  'other-agents': 'Other agents: Claude Code, Codex, MCP',
  about: `About ${brand.name}`,
};

export function MainWindow() {
  const route = useRoute();
  const location = useMemo(() => parseLocation(route), [route]);
  const view = location.view;

  const { settings, update: updateSettings, reload: reloadSettings } = useMainSettings();
  const system = useSystemInfo();
  const updates = useUpdates();
  const live = useDictationLive();
  const toasts = useToasts({ max: 4, duration: 7000 });

  const [paletteOpen, setPaletteOpen] = useState(false);
  const [updateOpen, setUpdateOpen] = useState(false);
  const [updateOrigin, setUpdateOrigin] = useState<Element | null>(null);
  const [paletteOrigin, setPaletteOrigin] = useState<Element | null>(null);
  const [relaunching, setRelaunching] = useState(false);
  const [lastScribe, setLastScribe] = useState<ScribeView>('home');
  const [lastMode, setLastMode] = useState<FlowMode>('scribe');
  const [spied, setSpied] = useState<SettingsSection>(location.section ?? 'keyboard');
  const [requestToken, setRequestToken] = useState(0);
  const [announcement, setAnnouncement] = useState('');
  const pending = useRef<NavRequest | null>(null);
  const focusOnArrive = useRef(false);
  const mainRef = useRef<HTMLElement | null>(null);
  const userChecked = useRef(false);

  const mode: FlowMode = modeOf(view) ?? lastMode;
  const apple = (system?.platform ?? 'macos') === 'macos';

  useEffect(() => {
    if (isScribeView(view)) setLastScribe(view);
    const m = modeOf(view);
    if (m) setLastMode(m);
  }, [view]);

  // Other surfaces write settings straight to the bridge; read them again whenever the screen changes.
  const firstView = useRef(true);
  useEffect(() => {
    if (firstView.current) {
      firstView.current = false;
      return;
    }
    void reloadSettings();
  }, [view, reloadSettings]);

  /* ---------------------------------------------------------- navigation */

  const go = useCallback((target: View, options: GoOptions = {}) => {
    const next = routeFor({ view: target, section: options.section });
    if (next !== currentRoute()) navigate(next);
    pending.current = { ...options, view: target, token: Date.now() };
    focusOnArrive.current = Boolean(options.focus) && !options.section;
    setRequestToken((t) => t + 1);
  }, []);

  const takeRequest = useCallback((target: View) => {
    const request = pending.current;
    if (!request || request.view !== target) return null;
    pending.current = null;
    return request;
  }, []);

  // A new screen starts at the top; a jump from the command menu also moves focus to its heading.
  const shownView = useRef<View | null>(null);
  useLayoutEffect(() => {
    // Only on a real change of screen: effects that run twice (React's StrictMode) must not undo a jump.
    if (shownView.current !== null && shownView.current !== view && mainRef.current) mainRef.current.scrollTop = 0;
    shownView.current = view;
  }, [view]);

  useEffect(() => {
    if (!focusOnArrive.current) return;
    focusOnArrive.current = false;
    const heading = mainRef.current?.querySelector<HTMLElement>('h1');
    if (!heading) return;
    if (!heading.hasAttribute('tabindex')) heading.setAttribute('tabindex', '-1');
    heading.focus({ preventScroll: true });
  }, [requestToken, view]);

  // Native code can ask the window to show a screen (for example from the menu bar).
  useEffect(
    () =>
      bridge.on('navigate', ({ route: target }) => {
        const next = parseLocation(target);
        go(next.view, { section: next.section, focus: true });
      }),
    [go],
  );

  /* ---------------------------------------------------------- window */

  // The theme setting pins light or dark; System follows macOS. Restored when the window unmounts (browser preview).
  useEffect(() => {
    const root = document.documentElement;
    const before = root.getAttribute('data-theme');
    const title = document.title;
    return () => {
      if (before === null) root.removeAttribute('data-theme');
      else root.setAttribute('data-theme', before);
      document.title = title;
    };
  }, []);

  useEffect(() => {
    const theme = settings?.theme;
    if (!theme) return;
    if (theme === 'system') document.documentElement.removeAttribute('data-theme');
    else document.documentElement.setAttribute('data-theme', theme);
  }, [settings?.theme]);

  useEffect(() => {
    document.title = view === 'home' ? brand.name : `${VIEWS[view].label} · ${brand.name}`;
  }, [view]);

  /* ---------------------------------------------------------- notices */

  const { push, dismiss, hold, items: toastItems } = toasts;

  /** Opens the update dialog; with an origin, its outlines start from the control that was pressed. */
  const openUpdate = useCallback((origin?: Element | null) => {
    setUpdateOrigin(origin ?? null);
    setUpdateOpen(true);
  }, []);
  const notify = useCallback(
    (notice: Notice) => {
      const id = push(notice);
      setAnnouncement(`${notice.title}. ${notice.message ?? ''}`);
      return id;
    },
    [push],
  );

  useEffect(
    () =>
      bridge.on('learned-word', (entry) => {
        const id = `learned-${entry.id}`;
        notify({
          id,
          kind: 'success',
          title: `Learned “${entry.term}”`,
          message: 'You fixed its spelling, so it is in your dictionary now.',
          action: {
            label: 'Undo',
            onAction: () => {
              dismiss(id);
              void bridge.dictionary.remove(entry.id).then(() => window.dispatchEvent(new Event(DICTIONARY_CHANGED)));
            },
          },
        });
      }),
    [notify, dismiss],
  );

  // Updates: one notice per ready version, and a word after a check the user asked for.
  const announcedVersion = useRef<string | null>(null);
  useEffect(() => {
    if (!updates) return;
    if (updates.state === 'ready' && updates.version && announcedVersion.current !== updates.version) {
      announcedVersion.current = updates.version;
      userChecked.current = false;
      notify({
        id: 'update-ready',
        kind: 'info',
        title: 'Update ready',
        message: `${brand.name} ${updates.version}. Relaunch whenever it suits you.`,
        action: { label: 'Update', onAction: () => openUpdate() },
      });
    } else if (userChecked.current && updates.state === 'up-to-date') {
      userChecked.current = false;
      notify({ id: 'update-none', kind: 'success', title: `${brand.name} is up to date`, message: `You have version ${updates.currentVersion}.` });
    } else if (userChecked.current && updates.state === 'error') {
      userChecked.current = false;
      notify({ id: 'update-error', kind: 'warning', title: 'Update check failed', message: updates.message ?? 'Check your connection and try again.' });
    }
  }, [updates, notify]);

  const checkForUpdates = useCallback(() => {
    userChecked.current = true;
    void bridge.updates.check();
  }, []);

  const relaunch = useCallback(async () => {
    setRelaunching(true);
    try {
      await bridge.updates.installAndRelaunch();
      // Natively the app relaunches before this line. The browser preview only pretends.
      dismiss('update-ready');
      setUpdateOpen(false);
      if (!isNative) notify({ kind: 'success', title: 'Update installed', message: 'In the browser preview nothing relaunches.' });
    } finally {
      setRelaunching(false);
    }
  }, [dismiss, notify]);

  /* ---------------------------------------------------------- keys */

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (!(event.metaKey || event.ctrlKey) || event.altKey || event.shiftKey || event.defaultPrevented) return;
      const k = event.key.toLowerCase();
      if (k !== 'k' && k !== ',') return;
      // Another dialog is open: leave its keys alone.
      const modal = document.querySelector('[aria-modal="true"]');
      if (modal && modal.getAttribute('aria-label') !== 'Command menu') return;
      event.preventDefault();
      if (event.repeat) return;
      if (k === 'k') {
        setPaletteOrigin(null);
        setPaletteOpen((open) => !open);
      }
      else {
        setPaletteOpen(false);
        go('settings', { focus: true });
      }
    };
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [go]);

  /* ---------------------------------------------------------- commands */

  const commands = useMemo<MenuCommand[]>(() => {
    const list: MenuCommand[] = [];
    for (const v of SCRIBE_VIEWS) list.push({ item: { label: VIEWS[v].label, group: 'Go to' }, run: () => go(v, { focus: true }) });
    list.push({ item: { label: 'Settings', group: 'Go to', shortcut: apple ? ['cmd', ','] : undefined, keywords: 'preferences options' }, run: () => go('settings', { focus: true }) });
    for (const s of SETTINGS_SECTIONS) {
      list.push({ item: { label: SECTION_COMMAND_LABEL[s.id], group: 'Settings', keywords: s.keywords }, run: () => go('settings', { section: s.id, focus: true }) });
    }
    list.push(
      { item: { label: 'Switch to Scribe', group: 'Modes', keywords: 'dictation dictate' }, run: () => go(lastScribe, { focus: true }) },
      { item: { label: 'Switch to Agent', group: 'Modes', keywords: 'tasks assistant' }, run: () => go('agent', { focus: true }) },
      { item: { label: 'Switch to Code', group: 'Modes', keywords: 'programming project' }, run: () => go('code', { focus: true }) },
      { item: { label: 'Start dictation', group: 'Actions', keywords: 'talk speak record hands-free try' }, run: () => go('home', { action: 'dictate' }) },
      { item: { label: 'Check for updates', group: 'Actions', keywords: 'upgrade version' }, run: checkForUpdates },
    );
    if (updates?.state === 'ready') {
      list.push({ item: { label: `Relaunch to update to ${updates.version ?? 'the new version'}`, group: 'Actions', keywords: 'install update' }, run: () => openUpdate() });
    }
    list.push(
      { item: { label: 'Add a word to the dictionary', group: 'Actions', keywords: 'name spelling vocabulary' }, run: () => go('dictionary', { action: 'add-word' }) },
      { item: { label: 'Add a snippet', group: 'Actions', keywords: 'shortcut expansion text' }, run: () => go('snippets', { action: 'add-snippet' }) },
    );
    if (settings) {
      list.push({
        item: { label: settings.smartMode ? 'Turn Smart mode off' : 'Turn Smart mode on', group: 'Actions', keywords: 'context prompt mode style' },
        run: () => void updateSettings({ smartMode: !settings.smartMode }),
      });
      const themes = [
        { value: 'dark', label: 'Use the dark theme' },
        { value: 'light', label: 'Use the light theme' },
        { value: 'system', label: `Match the ${apple ? 'macOS' : 'system'} theme` },
      ] as const;
      for (const t of themes) {
        if (t.value !== settings.theme) list.push({ item: { label: t.label, group: 'Actions', keywords: 'appearance theme' }, run: () => void updateSettings({ theme: t.value }) });
      }
    }
    return list;
  }, [go, apple, lastScribe, checkForUpdates, updates?.state, updates?.version, settings, updateSettings]);

  /* ---------------------------------------------------------- context */

  const context = useMemo<MainContextValue>(
    () => ({
      settings,
      updateSettings,
      system,
      go,
      requestToken,
      takeRequest,
      notify,
      dismissNotice: dismiss,
      openUpdate,
    }),
    [settings, updateSettings, system, go, requestToken, takeRequest, notify, dismiss, openUpdate],
  );

  /* ---------------------------------------------------------- render */

  let screen;
  if (view === 'home') screen = <HomeScreen />;
  else if (view === 'history') screen = <HistoryScreen />;
  else if (view === 'dictionary') screen = <DictionaryScreen />;
  else if (view === 'snippets') screen = <SnippetsScreen />;
  else if (view === 'smart') screen = <SmartModeScreen />;
  else if (view === 'agent') screen = <AgentScreen />;
  else if (view === 'code') screen = <CodeScreen />;

  const ids = modeTabIds(MODE_ID_PREFIX, mode);
  const showUpdate = updates?.state === 'ready' || relaunching;
  const bubbleVisible = !isNative && settings?.bubble !== 'never' && live.snapshot.state !== 'hidden';

  return (
    <MainContext.Provider value={context}>
      <div className="flex h-dvh min-h-[520px] w-full min-w-[760px] overflow-hidden bg-paper text-ink">
        <button
          type="button"
          onClick={() => mainRef.current?.focus()}
          className="sr-only focus:not-sr-only focus:absolute focus:top-2 focus:left-2 focus:z-[1100] focus:bg-paper focus:px-3 focus:py-1 focus:font-pixel focus:text-px-1"
        >
          Skip to content
        </button>

        <Sidebar
          view={view}
          mode={mode}
          onModeChange={(m) => go(m === 'scribe' ? lastScribe : m)}
          onModeReselect={(m) => {
            if (view === 'settings') go(m === 'scribe' ? lastScribe : m);
          }}
          onNavigate={(v) => go(v)}
          settingsSection={spied}
          onSettingsSection={(section) => go('settings', { section, focus: true })}
          backView={lastMode === 'scribe' ? lastScribe : lastMode}
          onOpenPalette={(from) => {
            setPaletteOrigin(from ?? null);
            setPaletteOpen(true);
          }}
          paletteOpen={paletteOpen}
          apple={apple}
          talkKeys={pushKeyCaps(settings?.pushKey, system?.platform)}
          deviceWord={deviceWord(system?.platform)}
        />

        <div className="flex min-w-0 flex-1 flex-col">
          <div className="flex h-12 shrink-0 items-center justify-end gap-2 px-5">
            {showUpdate && (
              <UpdateButton
                state={relaunching ? 'installing' : 'ready'}
                version={updates?.version}
                label={`Update ${brand.name}`}
                onClick={(event) => openUpdate(event.currentTarget)}
              />
            )}
          </div>
          <main ref={mainRef} id="main-content" tabIndex={-1} aria-label={VIEWS[view].label} className="@container min-h-0 flex-1 overflow-y-auto outline-none">
            {view === 'settings' ? (
              <SettingsScreen section={location.section} onSpy={setSpied} />
            ) : (
              <div role="tabpanel" id={ids.panel} aria-labelledby={ids.tab} className="min-h-full">
                {screen}
              </div>
            )}
          </main>
        </div>
      </div>

      <CommandMenu open={paletteOpen} onOpenChange={setPaletteOpen} commands={commands} origin={paletteOrigin} />
      <UpdateDialog open={updateOpen} onOpenChange={setUpdateOpen} origin={updateOrigin} status={updates} relaunching={relaunching} onRelaunch={() => void relaunch()} />
      {/* An app asking to use Flow through MCP (D72): asked wherever you are in the window. */}
      <McpRequests />
      {/* An action another agent asked for, waiting for your OK: asked one at a time, from any screen. */}
      <McpAsks />
      {/* Browser preview: Flow's ring and cursor over any screen (Agent draws its own with its plan). Natively a separate window does this. */}
      {!isNative && view !== 'agent' && <AgentOverlay />}

      {toastItems.length > 0 && (
        <div className="fixed top-14 right-4 z-[60] w-96 max-w-[calc(100vw-2rem)]">
          <ToastStack items={toastItems} onDismiss={dismiss} onHoldChange={hold} header={false} title="Notices" />
        </div>
      )}
      <div aria-live="polite" className="sr-only">
        {announcement}
      </div>

      {bubbleVisible && (
        <div className="pointer-events-none fixed inset-x-0 bottom-6 z-50 flex justify-center">
          <div className="pointer-events-auto">
            <SpeechBubble
              snapshot={live.snapshot}
              getLevel={live.getLevel}
              onStop={() => void bridge.dictation.stop()}
              onCancel={() => void bridge.dictation.cancel()}
            />
          </div>
        </div>
      )}
    </MainContext.Provider>
  );
}
