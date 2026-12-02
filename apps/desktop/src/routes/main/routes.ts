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

export const SCRIBE_VIEWS: readonly ScribeView[] = ['home', 'history', 'dictionary', 'snippets', 'smart'];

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
  | 'history'
  | 'appearance'
  | 'updates'
  | 'privacy'
  | 'agent'
  | 'other-agents'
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
  { id: 'speech', label: 'Speech engine and models', icon: 'waveform', keywords: 'parakeet apple speech download model engine' },
  { id: 'polish', label: 'Polish model', icon: 'chip', keywords: 'language model apple intelligence foundation' },
  { id: 'history', label: 'History', icon: 'history', keywords: 'retention keep delete days' },
  { id: 'appearance', label: 'Appearance and startup', icon: 'sun', keywords: 'theme dark light launch at login' },
  { id: 'updates', label: 'Updates', icon: 'download', keywords: 'version channel stable dev check' },
  { id: 'privacy', label: 'Privacy', icon: 'shield', keywords: 'network telemetry offline data' },
  { id: 'agent', label: 'Agent', icon: 'agent', keywords: 'watch ninja background cursor remote model execution' },
  { id: 'other-agents', label: 'Other agents', icon: 'link', keywords: 'mcp claude code codex claude desktop plugin computer use clients connect' },
  { id: 'about', label: 'About', icon: 'info', keywords: 'version license github source' },
];

const SECTION_IDS = new Set<string>(SETTINGS_SECTIONS.map((s) => s.id));

/** The DOM id of a settings section, for scrolling and aria-labelledby. */
export const sectionDomId = (section: SettingsSection) => `settings-${section}`;

/* ------------------------------------------------------------ locations */

export interface Location {
  view: View;
  section?: SettingsSection;
}

const BASE = isNative ? '' : '/app';

/** Reads a route from the router (`/app/history` in the browser, `/history` natively). */
export function parseLocation(route: string): Location {
  let rest = route.split('?')[0] ?? '';
  if (rest === '/app' || rest.startsWith('/app/')) rest = rest.slice(4);
  const [first, second] = rest.split('/').filter(Boolean);
  switch (first) {
    case undefined:
    case 'home':
      return { view: 'home' };
    case 'history':
      return { view: 'history' };
    case 'dictionary':
      return { view: 'dictionary' };
    case 'snippets':
      return { view: 'snippets' };
    case 'smart-mode':
    case 'smart':
      return { view: 'smart' };
    case 'agent':
      return { view: 'agent' };
    case 'code':
      return { view: 'code' };
    case 'settings':
      return { view: 'settings', section: second && SECTION_IDS.has(second) ? (second as SettingsSection) : undefined };
    default:
      return { view: 'home' };
  }
}

/** The route for a location, as `navigate` from lib/router expects it. */
export function routeFor({ view, section }: Location): string {
  const path = VIEWS[view].path;
  const tail = [path, view === 'settings' ? section : undefined].filter(Boolean).join('/');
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
