/*
 * Where the main window is: one view at a time, mirrored to the address so
 * reloads, back and forward, and native deep links all land in the same place.
 *
 * Browser preview: /app, /app/history, /app/settings/updates ...
 * Native window:   #/, #/history, #/settings/updates ...
 */
import type { IconName } from '@ui/icons/icons';
import type { FlowMode } from '@ui/components/pixel';
import { isNative } from '@/bridge';
import { brand } from './brand';

export type ScribeView = 'home' | 'history' | 'dictionary' | 'snippets' | 'smart';
export type View = ScribeView | 'settings' | 'agent' | 'code';

export interface ViewInfo {
  label: string;
  icon: IconName;
  /** Path segment after the base, empty for Home. */
  path: string;
}

export const VIEWS: Record<View, ViewInfo> = {
  home: { label: 'Home', icon: 'mic', path: '' },
  history: { label: 'History', icon: 'history', path: 'history' },
  dictionary: { label: 'Dictionary', icon: 'dictionary', path: 'dictionary' },
  snippets: { label: 'Snippets', icon: 'snippet', path: 'snippets' },
  smart: { label: 'Smart mode', icon: 'bolt', path: 'smart-mode' },
  settings: { label: 'Settings', icon: 'settings', path: 'settings' },
  agent: { label: 'Agent', icon: 'agent', path: 'agent' },
  code: { label: 'Code', icon: 'code', path: 'code' },
};

/**
 * Scribe's views in the sidebar, in groups split by a rule (no labels): what
 * you said, your words, and what shapes the text.
 */
export const SCRIBE_GROUPS: readonly (readonly ScribeView[])[] = [
  ['home', 'history'],
  ['dictionary', 'snippets'],
  ['smart'],
];

export const SCRIBE_VIEWS: readonly ScribeView[] = SCRIBE_GROUPS.flat();

/*
 * Pages. No screen is a long scroll: what does not fit the window at its
 * default size (980 x 660) is split into pages, each with its own route. Agent
 * and Code list their pages in the sidebar; Home, Smart mode and the larger
 * Settings sections switch pages with tabs at the top of the content.
 */
export interface PageInfo {
  id: string;
  label: string;
  icon?: IconName;
  /** Extra words the command menu also matches. */
  keywords?: string;
}

export const VIEW_PAGES: Partial<Record<View, readonly PageInfo[]>> = {
  home: [
    { id: 'start', label: 'Home', icon: 'mic', keywords: 'get set up try it' },
    { id: 'how', label: 'How to dictate', icon: 'keyboard', keywords: 'tips hands-free keys' },
    { id: 'today', label: 'Today', icon: 'clock', keywords: 'words recent' },
    { id: 'streak', label: 'Streak', icon: 'fire-1', keywords: 'streak fire tokens money saved calendar' },
  ],
  smart: [
    { id: 'switches', label: 'Smart mode', icon: 'bolt', keywords: 'prompt mode on off' },
    { id: 'examples', label: 'What it does', icon: 'info', keywords: 'examples' },
    { id: 'styles', label: 'Styles', icon: 'style', keywords: 'formal casual tone' },
  ],
  agent: [
    { id: 'ask', label: 'Ask', icon: 'agent', keywords: 'plan run request' },
    { id: 'lessons', label: 'Lessons', icon: 'edit', keywords: 'teach me learn lesson board tutor study explain 3d' },
    { id: 'scheduled', label: 'Scheduled', icon: 'clock', keywords: 'schedule later every day cloud lid closed overnight' },
    { id: 'activity', label: 'Activity', icon: 'history', keywords: 'action log undo' },
    { id: 'knows', label: 'What Flow knows', icon: 'context', keywords: 'names contacts apps sites folders context learn' },
  ],
  code: [
    { id: 'task', label: 'Task', icon: 'edit', keywords: 'say type task card' },
    { id: 'session', label: 'Session', icon: 'terminal', keywords: 'terminal output' },
    { id: 'setup', label: 'Key and folder', icon: 'key', keywords: 'api key provider project folder' },
  ],
};

/** The page a view opens on, and the pages of a view. */
export function pagesOf(view: View): readonly PageInfo[] {
  return VIEW_PAGES[view] ?? [];
}
export function defaultPage(view: View): string | undefined {
  return VIEW_PAGES[view]?.[0]?.id;
}

export function isScribeView(view: View): view is ScribeView {
  return (SCRIBE_VIEWS as readonly View[]).includes(view);
}

/* ------------------------------------------------------------ settings */

/*
 * Settings: one level of sections in the sidebar, and each section's pages as
 * tabs at the top of the content. Seven sections: General, Dictation, Flow,
 * Rules and access, Privacy and data, Performance, About. Earlier builds had
 * seventeen flat sections; LEGACY_SETTINGS maps each of their addresses to
 * its new page, so old links and native deep links still land.
 */
export type SettingsSection = 'general' | 'dictation' | 'flow' | 'access' | 'privacy' | 'performance' | 'about';

export interface SectionInfo {
  id: SettingsSection;
  label: string;
  icon: IconName;
  /** Extra words the command menu also matches, for the section and every page in it. */
  keywords?: string;
}

export const SETTINGS_SECTIONS: readonly SectionInfo[] = [
  { id: 'general', label: 'General', icon: 'sliders', keywords: 'preferences options' },
  { id: 'dictation', label: 'Dictation', icon: 'mic', keywords: 'scribe dictate transcribe' },
  // "ninja" stays a hidden keyword here and in the Flow pages (alias): Ghost
  // mode was called Ninja before, and a search for the old name still finds it.
  { id: 'flow', label: 'Flow', icon: 'agent', keywords: 'agent assistant watch ghost ninja background cursor' },
  { id: 'access', label: 'Permissions and safety', icon: 'shield', keywords: 'rules and access permissions allow ask' },
  { id: 'privacy', label: 'Privacy and data', icon: 'lock', keywords: 'data private' },
  { id: 'performance', label: 'Models and speed', icon: 'chip', keywords: 'battery quality balanced speed memory laptop older low power device model size download' },
  { id: 'about', label: 'About', icon: 'info', keywords: 'version license github source' },
];

const SECTION_IDS = new Set<string>(SETTINGS_SECTIONS.map((s) => s.id));

export interface SettingsPageInfo extends PageInfo {
  /** The command menu's line for the page. Without it: "Section: Page". */
  command?: string;
  /**
   * A sub-page of another page of the section (Apps that asked, under Other
   * agents): reached from that page, not a tab of its own. Its parent's tab
   * stays selected while it shows.
   */
  under?: string;
}

/** Each section's pages, in tab order. A section with one page has no tabs. */
export const SECTION_PAGES: Record<SettingsSection, readonly SettingsPageInfo[]> = {
  general: [
    { id: 'account', label: 'Account', icon: 'user', command: 'Account and plan: Free or Premium', keywords: 'account and plan premium free plan subscription sign in google billing pay' },
    { id: 'appearance', label: 'Appearance', icon: 'sun', command: 'Theme and launch at login', keywords: 'appearance and startup theme dark light launch at login name' },
    { id: 'keyboard', label: 'Keyboard', icon: 'keyboard', command: 'Keyboard settings', keywords: 'push to talk fn hotkey shortcut hands-free double tap' },
    { id: 'sound', label: 'Sound and feel', icon: 'sound-on', command: 'Sound and feel', keywords: 'volume sounds audio haptics trackpad tap feel the notch' },
    { id: 'updates', label: 'Updates', icon: 'download', command: 'Updates and channel', keywords: 'version channel stable dev check' },
  ],
  dictation: [
    { id: 'speech', label: 'Speech', icon: 'waveform', command: 'Speech engine, models and language', keywords: 'speech engine and language sounder parakeet whisper apple speech download model engine live transcript language english spanish locale' },
    { id: 'cleanup', label: 'Cleanup', icon: 'polish', command: 'Cleanup settings', keywords: 'filler words backtrack spoken formatting learn corrections' },
    { id: 'bubble', label: 'Speech bubble', icon: 'bubble', command: 'Speech bubble settings', keywords: 'overlay pill indicator' },
  ],
  flow: [
    { id: 'behavior', label: 'Behavior', icon: 'mode-watch', command: 'Flow: watch or ghost, and when it pauses', keywords: 'permissions execution watch ghost ninja when flow pauses manual auto rogue custom listen during tasks spoken progress obvious mode the notch pointer companion beside the pointer haptics' },
    { id: 'abilities', label: 'Abilities', icon: 'bolt', command: 'Flow: abilities', keywords: 'capabilities what flow can do buddies helpers' },
    { id: 'voice', label: 'Voice', icon: 'sound-on', command: 'Flow: voice', keywords: 'spoken replies voices pace pitch expressiveness volume preview download' },
    { id: 'wake', label: 'Wake word', icon: 'mic', command: 'Flow: wake word', keywords: 'hey flow trigger dictate call agent code ghost ninja' },
  ],
  access: [
    { id: 'permissions', label: 'Rules', icon: 'shield', command: 'When Flow asks: manual, auto, rogue or custom', keywords: 'permissions manual auto rogue custom when flow pauses hard limits' },
    { id: 'emergency', label: 'Emergency stop', icon: 'stop', command: 'Emergency stop: stop everything from the keyboard', keywords: 'panic abort cancel halt shortcut key taps right command stop everything' },
    { id: 'mac', label: 'Mac access', icon: 'lock', command: 'Mac access: what macOS allows', keywords: 'accessibility screen recording microphone automation network proxy offline exam kiosk lockdown full screen managed diagnostics fix' },
    { id: 'rules', label: 'Custom rules', icon: 'mode-custom', under: 'permissions', command: 'Custom rules', keywords: 'ask allow trusted folders sites tools' },
    { id: 'folders', label: 'Folders', icon: 'folder', command: 'Approved folders', keywords: 'approved folders files' },
    { id: 'other-agents', label: 'Other agents', icon: 'link', command: 'Other agents: Claude Code, Codex, MCP', keywords: 'mcp claude code codex claude desktop plugin computer use clients connect switch on off permission pauses connection' },
    { id: 'apps', label: 'Apps that asked', icon: 'app-window', under: 'other-agents', command: 'Other agents: Apps that asked', keywords: 'mcp clients allow deny forget' },
    { id: 'connect', label: 'Connect an app', icon: 'terminal', under: 'other-agents', command: 'Other agents: Connect an app', keywords: 'mcp setup claude code codex chatgpt desktop plugin vs code grok cursor' },
  ],
  privacy: [
    { id: 'privacy', label: 'Privacy', icon: 'lock', command: 'Privacy and network', keywords: 'network telemetry offline data' },
    { id: 'history', label: 'History', icon: 'history', command: 'History retention', keywords: 'retention keep delete days streak' },
    { id: 'knows', label: 'What Flow knows', icon: 'context', command: 'What Flow knows: where your data is', keywords: 'names contacts apps sites folders context learn data map cloud names' },
  ],
  performance: [
    { id: 'performance', label: 'Speed and battery', icon: 'power', command: 'Performance: quality, balanced, or battery', keywords: 'performance' },
    { id: 'polish', label: 'On this device', icon: 'chip', command: 'Polish model', keywords: 'polish model local helm tiller language model apple intelligence foundation' },
    { id: 'models', label: 'In the cloud', icon: 'runs-cloud', command: 'Cloud model for Flow', keywords: 'remote model leaves your mac provider key cloud on device local' },
  ],
  about: [{ id: 'about', label: 'About', icon: 'info', command: `About ${brand.name}` }],
};

export function sectionPages(section: SettingsSection): readonly SettingsPageInfo[] {
  return SECTION_PAGES[section] ?? [];
}

/** The pages shown as tabs: every page that is not a sub-page of another. */
export function sectionTabs(section: SettingsSection): readonly SettingsPageInfo[] {
  return sectionPages(section).filter((p) => !p.under);
}

/** The page a section shows for `page`: the page itself when it is one of the section's, else the first. */
export function settingsPage(section: SettingsSection, page: string | undefined): string {
  const pages = sectionPages(section);
  return pages.some((p) => p.id === page) ? (page as string) : (pages[0]?.id ?? section);
}

/** The tab that is selected for a page: its own, or its parent's for a sub-page. */
export function settingsTab(section: SettingsSection, page: string | undefined): string {
  const id = settingsPage(section, page);
  return sectionPages(section).find((p) => p.id === id)?.under ?? id;
}

/** The DOM id of a settings section, for scrolling and aria-labelledby. */
export const sectionDomId = (section: SettingsSection) => `settings-${section}`;

/** The DOM id of a settings page's title (a heading for screen readers under the section's tabs). */
export const pageTitleId = (page: string) => `settings-page-${page}-title`;

/**
 * Every address of the seventeen sections before (and their pages), with the
 * section and page it is on now. parseLocation reads these, so an old link, a
 * bookmark in the browser preview, or a native deep link lands on the page
 * that holds the same settings.
 */
/**
 * Pages that moved between the sections of today, so their addresses from
 * 0.2.x still land.
 */
export const MOVED_PAGES: Readonly<Record<string, string>> = {
  'dictation/polish': 'performance/polish',
  'flow/notch': 'flow/behavior',
  'flow/models': 'performance/models',
  'flow/emergency': 'access/emergency',
};

export const LEGACY_SETTINGS: Readonly<Record<string, { section: SettingsSection; page: string; pages?: Readonly<Record<string, string>> }>> = {
  keyboard: { section: 'general', page: 'keyboard' },
  sound: { section: 'general', page: 'sound' },
  appearance: { section: 'general', page: 'appearance' },
  updates: { section: 'general', page: 'updates' },
  account: { section: 'general', page: 'account' },
  bubble: { section: 'dictation', page: 'bubble' },
  cleanup: { section: 'dictation', page: 'cleanup' },
  language: { section: 'dictation', page: 'speech' },
  speech: { section: 'dictation', page: 'speech' },
  polish: { section: 'performance', page: 'polish' },
  history: { section: 'privacy', page: 'history' },
  agent: {
    section: 'flow',
    page: 'behavior',
    // Permissions held how a plan runs, when Flow pauses, listening and the pointer: Flow > Behavior now.
    pages: { permissions: 'flow/behavior', rules: 'access/rules', voice: 'flow/voice', wake: 'flow/wake', folders: 'access/folders', remote: 'performance/models' },
  },
  'other-agents': {
    section: 'access',
    page: 'other-agents',
    pages: { connection: 'access/other-agents', apps: 'access/apps', connect: 'access/connect' },
  },
};

/** Reads `/settings/<first>/<second>`: a section of today, or an address from before. */
function parseSettings(first: string | undefined, second: string | undefined): Pick<Location, 'section' | 'page'> {
  if (!first) return {};
  const now = second ? MOVED_PAGES[`${first}/${second}`] : undefined;
  if (now) {
    const [section, page] = now.split('/') as [SettingsSection, string];
    return { section, page };
  }
  if (SECTION_IDS.has(first)) {
    const section = first as SettingsSection;
    return { section, page: knownPage(sectionPages(section), second) };
  }
  const old = LEGACY_SETTINGS[first];
  if (!old) return {};
  const moved = second ? old.pages?.[second] : undefined;
  if (moved) {
    const [section, page] = moved.split('/') as [SettingsSection, string];
    return { section, page };
  }
  return { section: old.section, page: old.page };
}

/** One line of the command menu for a settings page. */
export interface SettingsCommand {
  label: string;
  keywords: string;
  section: SettingsSection;
  page: string;
}

/**
 * The command menu's settings lines: one per page, with the section's words
 * and the page's own, so every word that found a setting before still finds it.
 */
export function settingsCommands(): SettingsCommand[] {
  const out: SettingsCommand[] = [];
  for (const s of SETTINGS_SECTIONS) {
    for (const p of sectionPages(s.id)) {
      const label = p.command ?? (sectionPages(s.id).length === 1 ? s.label : `${s.label}: ${p.label}`);
      out.push({ label, keywords: ['settings', s.label, p.label, s.keywords, p.keywords].filter(Boolean).join(' '), section: s.id, page: p.id });
    }
  }
  return out;
}

/* ------------------------------------------------------------ locations */

export interface Location {
  view: View;
  section?: SettingsSection;
  /** A page of the view, or of the Settings section. Undefined means its first page. */
  page?: string;
}

const knownPage = (list: readonly PageInfo[], id: string | undefined) => (id && list.some((p) => p.id === id) ? id : undefined);

const BASE = isNative ? '' : '/app';

/** Reads a route from the router (`/app/history` in the browser, `/history` natively). */
export function parseLocation(route: string): Location {
  let rest = route.split('?')[0] ?? '';
  if (rest === '/app' || rest.startsWith('/app/')) rest = rest.slice(4);
  const [first, second, third] = rest.split('/').filter(Boolean);
  switch (first) {
    case undefined:
      return { view: 'home' };
    case 'home':
      return { view: 'home', page: knownPage(pagesOf('home'), second) };
    case 'history':
      return { view: 'history' };
    case 'dictionary':
      return { view: 'dictionary' };
    case 'snippets':
      return { view: 'snippets' };
    case 'smart-mode':
    case 'smart':
      return { view: 'smart', page: knownPage(pagesOf('smart'), second) };
    case 'what-flow-knows':
    case 'context':
      // One home for it, under Agent; the old address still lands.
      return { view: 'agent', page: 'knows' };
    case 'agent':
      // "What Flow can do" is Settings, Flow, Abilities now.
      if (second === 'about') return { view: 'settings', section: 'flow', page: 'abilities' };
      return { view: 'agent', page: knownPage(pagesOf('agent'), second) };
    case 'code':
      return { view: 'code', page: knownPage(pagesOf('code'), second) };
    case 'settings':
      return { view: 'settings', ...parseSettings(second, third) };
    default:
      return { view: 'home' };
  }
}

/** The route for a location, as `navigate` from lib/router expects it. */
export function routeFor({ view, section, page }: Location): string {
  const path = VIEWS[view].path;
  let parts: (string | undefined)[];
  if (view === 'settings') {
    const first = section ? sectionPages(section)[0]?.id : undefined;
    parts = [path, section, section && page && page !== first ? page : undefined];
  } else {
    // A view's first page has no segment of its own (/agent is Ask); Home's other pages live under /home.
    const first = defaultPage(view);
    const sub = page && page !== first ? page : undefined;
    parts = view === 'home' && sub ? ['home', sub] : [path, sub];
  }
  const tail = parts.filter(Boolean).join('/');
  if (!tail) return BASE || '/';
  return `${BASE}/${tail}`;
}

/** An href that works for links: a hash route natively, a path in the browser. */
export function hrefFor(location: Location): string {
  const route = routeFor(location);
  return isNative ? `#${route}` : route;
}

/** The mode a view belongs to. Settings has none of its own. */
export function modeOf(view: View): FlowMode | null {
  if (view === 'agent' || view === 'code') return view;
  if (view === 'settings') return null;
  return 'scribe';
}
