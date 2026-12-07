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

export type ScribeView = 'home' | 'history' | 'dictionary' | 'snippets' | 'smart' | 'context';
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
  context: { label: 'What Flow knows', icon: 'context', path: 'what-flow-knows' },
  settings: { label: 'Settings', icon: 'settings', path: 'settings' },
  agent: { label: 'Agent', icon: 'agent', path: 'agent' },
  code: { label: 'Code', icon: 'code', path: 'code' },
};

export const SCRIBE_VIEWS: readonly ScribeView[] = ['home', 'history', 'dictionary', 'snippets', 'smart', 'context'];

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
    { id: 'activity', label: 'Activity', icon: 'history', keywords: 'action log undo' },
    { id: 'knows', label: 'What Flow knows', icon: 'context', keywords: 'names contacts apps sites folders context learn' },
    { id: 'about', label: 'What Flow can do', icon: 'chip', keywords: 'capabilities remote model' },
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

export type SettingsSection =
  | 'keyboard'
  | 'sound'
  | 'bubble'
  | 'cleanup'
  | 'language'
  | 'speech'
  | 'polish'
  | 'performance'
  | 'history'
  | 'appearance'
  | 'updates'
  | 'privacy'
  | 'agent'
  | 'other-agents'
  | 'account'
  | 'about';

export interface SectionInfo {
  id: SettingsSection;
  label: string;
  icon: IconName;
  /** Extra words the command menu also matches. */
  keywords?: string;
}

export const SETTINGS_SECTIONS: readonly SectionInfo[] = [
  { id: 'keyboard', label: 'Keyboard', icon: 'keyboard', keywords: 'push to talk fn hotkey shortcut hands-free double tap' },
  { id: 'sound', label: 'Sound', icon: 'sound-on', keywords: 'volume sounds audio' },
  { id: 'bubble', label: 'Speech bubble', icon: 'bubble', keywords: 'overlay pill indicator' },
  { id: 'cleanup', label: 'Cleanup', icon: 'polish', keywords: 'filler words backtrack spoken formatting learn corrections' },
  { id: 'language', label: 'Language', icon: 'language', keywords: 'english spanish locale' },
  { id: 'speech', label: 'Speech engine and models', icon: 'waveform', keywords: 'sounder parakeet whisper apple speech download model engine' },
  { id: 'polish', label: 'Polish model', icon: 'chip', keywords: 'helm tiller language model apple intelligence foundation' },
  { id: 'performance', label: 'Performance', icon: 'power', keywords: 'battery quality balanced speed memory laptop older low power device model size download' },
  { id: 'history', label: 'History', icon: 'history', keywords: 'retention keep delete days' },
  { id: 'appearance', label: 'Appearance and startup', icon: 'sun', keywords: 'theme dark light launch at login' },
  { id: 'updates', label: 'Updates', icon: 'download', keywords: 'version channel stable dev check' },
  { id: 'privacy', label: 'Privacy', icon: 'shield', keywords: 'network telemetry offline data' },
  // "ninja" stays a hidden keyword here and in the Agent pages (alias): Ghost
  // mode was called Ninja before, and a search for the old name still finds it.
  { id: 'agent', label: 'Agent', icon: 'agent', keywords: 'watch ghost ninja background cursor remote model execution' },
  { id: 'other-agents', label: 'Other agents', icon: 'link', keywords: 'mcp claude code codex claude desktop plugin computer use clients connect' },
  { id: 'account', label: 'Account and plan', icon: 'user', keywords: 'premium free plan subscription sign in google billing pay' },
  { id: 'about', label: 'About', icon: 'info', keywords: 'version license github source' },
];

const SECTION_IDS = new Set<string>(SETTINGS_SECTIONS.map((s) => s.id));

/** Settings sections too big for one page, split into pages with tabs at the top. */
export const SECTION_PAGES: Partial<Record<SettingsSection, readonly PageInfo[]>> = {
  agent: [
    { id: 'permissions', label: 'Permissions', icon: 'shield', keywords: 'watch ghost ninja manual auto rogue custom' },
    { id: 'rules', label: 'Custom rules', icon: 'mode-custom', keywords: 'ask allow trusted folders sites tools' },
    { id: 'voice', label: 'Voice', icon: 'sound-on', keywords: 'spoken replies voices pace pitch expressiveness volume preview download' },
    { id: 'wake', label: 'Wake word', icon: 'mic', keywords: 'hey flow trigger dictate call agent code ghost ninja' },
    { id: 'folders', label: 'Folders', icon: 'folder', keywords: 'approved folders files' },
    { id: 'remote', label: 'Remote model', icon: 'runs-cloud', keywords: 'leaves your mac provider key cloud' },
  ],
  'other-agents': [
    { id: 'connection', label: 'Connection', icon: 'link', keywords: 'switch on off permission pauses' },
    { id: 'apps', label: 'Apps that asked', icon: 'app-window', keywords: 'clients allow deny forget' },
    { id: 'connect', label: 'Connect an app', icon: 'terminal', keywords: 'setup claude code codex chatgpt desktop plugin vs code grok cursor' },
  ],
};

export function sectionPages(section: SettingsSection): readonly PageInfo[] {
  return SECTION_PAGES[section] ?? [];
}

/** The DOM id of a settings section, for scrolling and aria-labelledby. */
export const sectionDomId = (section: SettingsSection) => `settings-${section}`;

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
      return { view: 'context' };
    case 'agent':
      return { view: 'agent', page: knownPage(pagesOf('agent'), second) };
    case 'code':
      return { view: 'code', page: knownPage(pagesOf('code'), second) };
    case 'settings': {
      const section = second && SECTION_IDS.has(second) ? (second as SettingsSection) : undefined;
      return { view: 'settings', section, page: section ? knownPage(sectionPages(section), third) : undefined };
    }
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
