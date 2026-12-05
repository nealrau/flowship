// The pixel icon for an app Flow is using (idea 3). Owner: artist.
// Contract (docs/flow-upgrade/contracts.md): Ghost mode's indicator calls
// `appIconFor` with what the system knows about the app and always gets an
// app icon back, the generic app icon when the app has none of its own.
//
// Every icon here is FlowShip's own drawing of the idea of the app, never a
// copy of the app's logo. See docs/design/icons.md.
//
// Callers must use `appIconFor` and `appIconNames`. Never pick app icons by
// the `app-` prefix: `app-window` is a general icon, not an app icon.
import type { IconName } from './icons';

/** Every app icon, `app-generic` last. Exported for tests and for the preview sheet. */
export const appIconNames = [
  'app-safari', 'app-chrome', 'app-firefox', 'app-edge', 'app-arc',
  'app-mail', 'app-gmail', 'app-outlook',
  'app-messages', 'app-whatsapp', 'app-teams', 'app-slack', 'app-discord', 'app-zoom', 'app-facetime',
  'app-music', 'app-spotify', 'app-photos',
  'app-app-store', 'app-claude', 'app-chatgpt', 'app-codex',
  'app-terminal', 'app-vs-code', 'app-xcode',
  'app-finder', 'app-file-explorer', 'app-system-settings',
  'app-notes', 'app-calendar', 'app-reminders', 'app-maps',
  'app-textedit', 'app-preview', 'app-pages', 'app-numbers', 'app-keynote',
  'app-word', 'app-excel', 'app-powerpoint',
  'app-notion', 'app-figma', 'app-google',
  'app-generic',
] as const satisfies readonly IconName[];

export type AppIconName = (typeof appIconNames)[number];

const GENERIC: AppIconName = 'app-generic';

const table = (entries: ReadonlyArray<readonly [string, AppIconName]>): ReadonlyMap<string, AppIconName> => new Map(entries);

/** Exact macOS bundle ids and Windows executable names, lower case. */
const BY_ID = table([
  // macOS bundle ids
  ['com.apple.safari', 'app-safari'],
  ['com.apple.mobilesms', 'app-messages'],
  ['com.apple.mail', 'app-mail'],
  ['com.apple.music', 'app-music'],
  ['com.apple.appstore', 'app-app-store'],
  ['com.apple.terminal', 'app-terminal'],
  ['com.apple.finder', 'app-finder'],
  ['com.apple.notes', 'app-notes'],
  ['com.apple.ical', 'app-calendar'],
  ['com.apple.reminders', 'app-reminders'],
  ['com.apple.systempreferences', 'app-system-settings'],
  ['com.apple.photos', 'app-photos'],
  ['com.apple.maps', 'app-maps'],
  ['com.apple.facetime', 'app-facetime'],
  ['com.apple.preview', 'app-preview'],
  ['com.apple.textedit', 'app-textedit'],
  ['com.apple.iwork.pages', 'app-pages'],
  ['com.apple.iwork.numbers', 'app-numbers'],
  ['com.apple.iwork.keynote', 'app-keynote'],
  ['com.apple.dt.xcode', 'app-xcode'],
  ['com.googlecode.iterm2', 'app-terminal'],
  ['com.google.chrome', 'app-chrome'],
  ['com.google.chrome.beta', 'app-chrome'],
  ['com.google.chrome.dev', 'app-chrome'],
  ['com.google.chrome.canary', 'app-chrome'],
  ['org.mozilla.firefox', 'app-firefox'],
  ['com.microsoft.edgemac', 'app-edge'],
  ['com.microsoft.edgemac.beta', 'app-edge'],
  ['com.microsoft.edgemac.dev', 'app-edge'],
  ['com.microsoft.edgemac.canary', 'app-edge'],
  ['company.thebrowser.browser', 'app-arc'],
  ['com.microsoft.word', 'app-word'],
  ['com.microsoft.excel', 'app-excel'],
  ['com.microsoft.powerpoint', 'app-powerpoint'],
  ['com.microsoft.outlook', 'app-outlook'],
  ['com.microsoft.teams', 'app-teams'],
  ['com.microsoft.teams2', 'app-teams'],
  ['com.microsoft.vscode', 'app-vs-code'],
  ['com.microsoft.vscodeinsiders', 'app-vs-code'],
  ['com.visualstudio.code.oss', 'app-vs-code'],
  ['com.tinyspeck.slackmacgap', 'app-slack'],
  ['com.hnc.discord', 'app-discord'],
  ['us.zoom.xos', 'app-zoom'],
  ['net.whatsapp.whatsapp', 'app-whatsapp'],
  ['com.spotify.client', 'app-spotify'],
  ['notion.id', 'app-notion'],
  ['com.figma.desktop', 'app-figma'],
  ['google', 'app-google'],
  ['com.anthropic.claudefordesktop', 'app-claude'],
  ['com.openai.chat', 'app-chatgpt'],
  ['com.openai.codex', 'app-codex'],
  // Windows executables
  ['chrome.exe', 'app-chrome'],
  ['msedge.exe', 'app-edge'],
  ['firefox.exe', 'app-firefox'],
  ['arc.exe', 'app-arc'],
  ['explorer.exe', 'app-file-explorer'],
  ['code.exe', 'app-vs-code'],
  ['code - insiders.exe', 'app-vs-code'],
  ['winword.exe', 'app-word'],
  ['excel.exe', 'app-excel'],
  ['powerpnt.exe', 'app-powerpoint'],
  ['outlook.exe', 'app-outlook'],
  ['olk.exe', 'app-outlook'],
  ['teams.exe', 'app-teams'],
  ['ms-teams.exe', 'app-teams'],
  ['slack.exe', 'app-slack'],
  ['discord.exe', 'app-discord'],
  ['zoom.exe', 'app-zoom'],
  ['whatsapp.exe', 'app-whatsapp'],
  ['spotify.exe', 'app-spotify'],
  ['notion.exe', 'app-notion'],
  ['figma.exe', 'app-figma'],
  ['chatgpt.exe', 'app-chatgpt'],
  ['claude.exe', 'app-claude'],
  ['codex.exe', 'app-codex'],
  ['windowsterminal.exe', 'app-terminal'],
  ['wt.exe', 'app-terminal'],
  ['cmd.exe', 'app-terminal'],
  ['powershell.exe', 'app-terminal'],
  ['pwsh.exe', 'app-terminal'],
  ['notepad.exe', 'app-textedit'],
  ['systemsettings.exe', 'app-system-settings'],
]);

/** Helper and system executables that are never the app itself, whatever name they are given. */
const HELPERS: ReadonlySet<string> = new Set([
  'msedgewebview2.exe', 'crashpad_handler.exe', 'chrome_crashpad_handler.exe', 'chrome_proxy.exe',
  'notification_helper.exe', 'elevation_service.exe', 'updater.exe', 'update.exe', 'squirrel.exe',
  'setup.exe', 'installer.exe', 'uninstall.exe', 'helper.exe', 'conhost.exe', 'dllhost.exe',
  'svchost.exe', 'rundll32.exe', 'werfault.exe', 'applicationframehost.exe',
]);

/** Browsers' ids, with or without an icon of their own. A web app's name only counts under one of these. */
const BROWSER_IDS: ReadonlySet<string> = new Set([
  'com.apple.safari', 'com.google.chrome', 'com.google.chrome.beta', 'com.google.chrome.dev', 'com.google.chrome.canary',
  'org.mozilla.firefox', 'com.microsoft.edgemac', 'com.microsoft.edgemac.beta', 'com.microsoft.edgemac.dev',
  'com.microsoft.edgemac.canary', 'company.thebrowser.browser', 'com.brave.browser', 'com.operasoftware.opera',
  'com.vivaldi.vivaldi', 'org.chromium.chromium',
  'chrome.exe', 'msedge.exe', 'firefox.exe', 'arc.exe', 'brave.exe', 'opera.exe', 'vivaldi.exe',
]);

/** Web apps used inside a browser, found by their whole display name. */
const WEB_APPS = table([
  ['gmail', 'app-gmail'],
  ['google mail', 'app-gmail'],
  ['google calendar', 'app-calendar'],
  ['google maps', 'app-maps'],
]);

/** Whole display names (lower case, "Microsoft", "Apple", "Google" and "Mozilla" prefixes also tried without). */
const BY_NAME = table([
  ['safari', 'app-safari'],
  ['chrome', 'app-chrome'],
  ['chromium', 'app-chrome'],
  ['firefox', 'app-firefox'],
  ['edge', 'app-edge'],
  ['arc', 'app-arc'],
  ['mail', 'app-mail'],
  ['outlook', 'app-outlook'],
  ['messages', 'app-messages'],
  ['whatsapp', 'app-whatsapp'],
  ['teams', 'app-teams'],
  ['slack', 'app-slack'],
  ['discord', 'app-discord'],
  ['zoom', 'app-zoom'],
  ['zoom.us', 'app-zoom'],
  ['facetime', 'app-facetime'],
  ['music', 'app-music'],
  ['spotify', 'app-spotify'],
  ['photos', 'app-photos'],
  ['app store', 'app-app-store'],
  ['claude', 'app-claude'],
  ['chatgpt', 'app-chatgpt'],
  ['codex', 'app-codex'],
  ['terminal', 'app-terminal'],
  ['iterm', 'app-terminal'],
  ['iterm2', 'app-terminal'],
  ['warp', 'app-terminal'],
  ['windows terminal', 'app-terminal'],
  ['windows powershell', 'app-terminal'],
  ['powershell', 'app-terminal'],
  ['command prompt', 'app-terminal'],
  ['visual studio code', 'app-vs-code'],
  ['vs code', 'app-vs-code'],
  ['vscode', 'app-vs-code'],
  ['code', 'app-vs-code'],
  ['xcode', 'app-xcode'],
  ['finder', 'app-finder'],
  ['file explorer', 'app-file-explorer'],
  ['windows explorer', 'app-file-explorer'],
  ['explorer', 'app-file-explorer'],
  ['system settings', 'app-system-settings'],
  ['system preferences', 'app-system-settings'],
  ['settings', 'app-system-settings'],
  ['notes', 'app-notes'],
  ['calendar', 'app-calendar'],
  ['reminders', 'app-reminders'],
  ['maps', 'app-maps'],
  ['textedit', 'app-textedit'],
  ['notepad', 'app-textedit'],
  ['preview', 'app-preview'],
  ['pages', 'app-pages'],
  ['numbers', 'app-numbers'],
  ['keynote', 'app-keynote'],
  ['word', 'app-word'],
  ['excel', 'app-excel'],
  ['powerpoint', 'app-powerpoint'],
  ['notion', 'app-notion'],
  ['figma', 'app-figma'],
  ['google', 'app-google'],
]);

/** Parts of a dotted bundle id that name an app, for ids that vary (per-user installs). Whole parts only. */
const BY_ID_PART = table([
  ['safari', 'app-safari'],
  ['firefox', 'app-firefox'],
  ['vscode', 'app-vs-code'],
  ['iterm2', 'app-terminal'],
]);

const VENDORS = ['microsoft ', 'apple ', 'google ', 'mozilla '];

/** Anything in, a string out. Never throws, even for a Symbol or an object whose toString throws. */
function text(value: unknown): string {
  if (typeof value === 'string') return value;
  if (value === null || value === undefined) return '';
  try {
    return String(value);
  } catch {
    return '';
  }
}

function fromName(raw: string): AppIconName | undefined {
  const name = raw.trim().toLowerCase().replace(/\s+/g, ' ').replace(/\.(app|exe)$/, '');
  if (!name) return undefined;
  const whole = BY_NAME.get(name);
  if (whole) return whole;
  for (const vendor of VENDORS) {
    if (name.startsWith(vendor)) {
      const rest = BY_NAME.get(name.slice(vendor.length));
      if (rest) return rest;
    }
  }
  return undefined;
}

function resolve(idIn: unknown, nameIn: unknown): AppIconName | undefined {
  const id = text(idIn).trim().toLowerCase();
  const name = text(nameIn);
  // Only the last segment of a path counts: a folder called "claude" says nothing about the app.
  const last = id.split(/[\\/]/).pop() ?? '';
  if (HELPERS.has(last)) return GENERIC;
  const known = BY_ID.get(id) ?? BY_ID.get(last);

  // A web app used inside a browser: the caller passes the browser's id (or none) and the web app's name.
  if (id === '' || BROWSER_IDS.has(id) || BROWSER_IDS.has(last)) {
    const web = WEB_APPS.get(name.trim().toLowerCase().replace(/\s+/g, ' '));
    if (web) return web;
  }
  if (known) return known;

  // Dotted bundle ids (not file names): whole dot-separated parts only.
  if (id.includes('.') && !/[\\/]/.test(id) && !id.endsWith('.exe')) {
    for (const part of id.split('.')) {
      const hit = BY_ID_PART.get(part);
      if (hit) return hit;
    }
  }
  // A macOS path: the outermost ".app" folder names the app ("/Applications/Safari.app/Contents/MacOS/Safari").
  // Every other folder name is ignored on purpose.
  if (/[\\/]/.test(id)) {
    const bundle = text(idIn).trim().split(/[\\/]/).find((part) => /\.app$/i.test(part));
    if (bundle) return fromName(bundle) ?? fromName(name);
  }
  return fromName(name);
}

/**
 * @param id   macOS bundle id ("com.apple.Safari") or Windows executable name or path ("chrome.exe"). Empty when
 *             unknown. The app's own id always wins over `name`.
 * @param name the app's display name, never a window title. When Flow works in a web app inside a browser, pass the
 *             browser's id and the web app's name ("Gmail").
 * @returns one of `appIconNames`, always: `app-generic` when the app has none of its own. Never throws.
 */
export function appIconFor(id: string, name?: string): AppIconName {
  try {
    const icon = resolve(id, name);
    return icon !== undefined && (appIconNames as readonly string[]).includes(icon) ? icon : GENERIC;
  } catch {
    return GENERIC;
  }
}
