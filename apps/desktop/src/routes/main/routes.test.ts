// Settings in seven sections (General, Dictation, Flow, Rules and access,
// Privacy and data, Performance, About), with pages as tabs. The seventeen
// sections before are frozen below as they were: every one of their addresses
// must still land on the page that holds the same settings, and every word
// that found them in the command menu must still find that page.
//   pnpm --filter @flowship/desktop exec vitest run routes
import { describe, expect, it } from 'vitest';
import { fuzzyMatch } from '@ui/components/fuzzy';
import screenSource from './settings-screen.tsx?raw';
import {
  LEGACY_SETTINGS,
  MOVED_PAGES,
  SCRIBE_GROUPS,
  SCRIBE_VIEWS,
  SECTION_PAGES,
  SETTINGS_SECTIONS,
  parseLocation,
  routeFor,
  sectionTabs,
  settingsCommands,
  settingsPage,
  settingsTab,
  type SettingsSection,
} from './routes';

interface OldPage {
  id: string;
  label: string;
  keywords: string;
}
interface OldSection {
  id: string;
  label: string;
  command: string;
  keywords: string;
  pages?: OldPage[];
  /** Where it is now: section/page. */
  now: string;
}

/** The sections and pages before the reorganization, with their command lines and keywords. */
const OLD: OldSection[] = [
  { id: 'keyboard', label: 'Keyboard', command: 'Keyboard settings', keywords: 'push to talk fn hotkey shortcut hands-free double tap', now: 'general/keyboard' },
  { id: 'sound', label: 'Sound', command: 'Sound settings', keywords: 'volume sounds audio', now: 'general/sound' },
  { id: 'bubble', label: 'Speech bubble', command: 'Speech bubble settings', keywords: 'overlay pill indicator', now: 'dictation/bubble' },
  { id: 'cleanup', label: 'Cleanup', command: 'Cleanup settings', keywords: 'filler words backtrack spoken formatting learn corrections', now: 'dictation/cleanup' },
  { id: 'language', label: 'Language', command: 'Language settings', keywords: 'english spanish locale', now: 'dictation/speech' },
  { id: 'speech', label: 'Speech engine and models', command: 'Speech engine and models', keywords: 'sounder parakeet whisper apple speech download model engine', now: 'dictation/speech' },
  { id: 'polish', label: 'Polish model', command: 'Polish model', keywords: 'helm tiller language model apple intelligence foundation', now: 'performance/polish' },
  { id: 'performance', label: 'Performance', command: 'Performance: quality, balanced, or battery', keywords: 'battery quality balanced speed memory laptop older low power device model size download', now: 'performance/performance' },
  { id: 'history', label: 'History', command: 'History retention', keywords: 'retention keep delete days', now: 'privacy/history' },
  { id: 'appearance', label: 'Appearance and startup', command: 'Theme and launch at login', keywords: 'theme dark light launch at login', now: 'general/appearance' },
  { id: 'updates', label: 'Updates', command: 'Updates and channel', keywords: 'version channel stable dev check', now: 'general/updates' },
  { id: 'privacy', label: 'Privacy', command: 'Privacy and network', keywords: 'network telemetry offline data', now: 'privacy/privacy' },
  {
    id: 'agent',
    label: 'Agent',
    command: 'Agent settings: permissions',
    keywords: 'watch ghost ninja background cursor remote model execution',
    now: 'flow/behavior',
    pages: [
      { id: 'permissions', label: 'Permissions', keywords: 'watch ghost ninja manual auto rogue custom' },
      { id: 'rules', label: 'Custom rules', keywords: 'ask allow trusted folders sites tools' },
      { id: 'voice', label: 'Voice', keywords: 'spoken replies voices pace pitch expressiveness volume preview download' },
      { id: 'wake', label: 'Wake word', keywords: 'hey flow trigger dictate call agent code ghost ninja' },
      { id: 'folders', label: 'Folders', keywords: 'approved folders files' },
      { id: 'remote', label: 'Remote model', keywords: 'leaves your mac provider key cloud' },
    ],
  },
  {
    id: 'other-agents',
    label: 'Other agents',
    command: 'Other agents: Claude Code, Codex, MCP',
    keywords: 'mcp claude code codex claude desktop plugin computer use clients connect',
    now: 'access/other-agents',
    pages: [
      { id: 'connection', label: 'Connection', keywords: 'switch on off permission pauses' },
      { id: 'apps', label: 'Apps that asked', keywords: 'clients allow deny forget' },
      { id: 'connect', label: 'Connect an app', keywords: 'setup claude code codex chatgpt desktop plugin vs code grok cursor' },
    ],
  },
  { id: 'account', label: 'Account and plan', command: 'Account and plan: Free or Premium', keywords: 'premium free plan subscription sign in google billing pay', now: 'general/account' },
  { id: 'about', label: 'About', command: 'About FlowShip', keywords: 'version license github source', now: 'about/about' },
];

/** Where each old page is now. */
const OLD_PAGES_NOW: Record<string, string> = {
  'agent/permissions': 'flow/behavior',
  'agent/rules': 'access/rules',
  'agent/voice': 'flow/voice',
  'agent/wake': 'flow/wake',
  'agent/folders': 'access/folders',
  'agent/remote': 'performance/models',
  'other-agents/connection': 'access/other-agents',
  'other-agents/apps': 'access/apps',
  'other-agents/connect': 'access/connect',
};

const where = (route: string) => {
  const l = parseLocation(route);
  return `${l.section}/${settingsPage(l.section as SettingsSection, l.page)}`;
};
const words = (text: string) => text.toLowerCase().split(/[^a-z0-9-]+/).filter(Boolean);
const commandWords = (at: string) => {
  const c = settingsCommands().find((x) => `${x.section}/${x.page}` === at);
  expect(c, `a command for ${at}`).toBeDefined();
  return new Set(words(`${c!.label} ${c!.keywords}`));
};

describe('the settings sections', () => {
  it('are seven, in this order, each with its pages', () => {
    expect(SETTINGS_SECTIONS.map((s) => s.label)).toEqual(['General', 'Dictation', 'Flow', 'Permissions and safety', 'Privacy and data', 'Models and speed', 'About']);
    const tabs = (s: SettingsSection) => sectionTabs(s).map((p) => p.label);
    // Short tab words for General so its five pages fit one row; the full names stay in the command menu and the sidebar.
    expect(tabs('general')).toEqual(['Account', 'Appearance', 'Keyboard', 'Sound and feel', 'Updates']);
    expect(tabs('dictation')).toEqual(['Speech', 'Cleanup', 'Speech bubble']);
    expect(tabs('flow')).toEqual(['Behavior', 'Abilities', 'Voice', 'Wake word']);
    expect(tabs('access')).toEqual(['When Flow asks', 'Emergency stop', 'Mac access', 'Folders', 'Other agents']);
    expect(tabs('privacy')).toEqual(['Privacy', 'History', 'What Flow knows']);
    expect(tabs('performance')).toEqual(['Speed and battery', 'On this device', 'In the cloud']);
    expect(tabs('about')).toHaveLength(1);
  });

  it('give every page a unique id, sub-pages a parent tab, and every page a body on the Settings screen', () => {
    const all = Object.values(SECTION_PAGES).flat();
    expect(new Set(all.map((p) => p.id)).size).toBe(all.length);
    for (const s of SETTINGS_SECTIONS) {
      for (const p of SECTION_PAGES[s.id]) {
        if (p.under) expect(sectionTabs(s.id).map((t) => t.id)).toContain(p.under);
        expect(screenSource, `settings-screen draws ${s.id}/${p.id}`).toContain(`case '${s.id}/${p.id}':`);
      }
    }
    // A sub-page keeps its parent's tab selected.
    expect(settingsTab('access', 'apps')).toBe('other-agents');
    expect(settingsTab('access', 'connect')).toBe('other-agents');
    expect(settingsTab('access', 'rules')).toBe('permissions');
    expect(settingsTab('flow', 'nope')).toBe('behavior');
  });

  it('give every page an address that reads back as the same page', () => {
    for (const s of SETTINGS_SECTIONS) {
      for (const p of SECTION_PAGES[s.id]) {
        const route = routeFor({ view: 'settings', section: s.id, page: p.id });
        expect(where(route), route).toBe(`${s.id}/${p.id}`);
      }
    }
    // A section's first page has no segment of its own, and Settings opens on General.
    expect(routeFor({ view: 'settings', section: 'flow', page: 'behavior' })).toBe('/app/settings/flow');
    expect(parseLocation('/app/settings').section).toBeUndefined();
  });
});

describe('the addresses from before', () => {
  it('land every old section on the page that holds its settings', () => {
    for (const old of OLD) {
      expect(where(`/app/settings/${old.id}`), old.id).toBe(old.now);
      // Natively the same address comes as a hash route, and from native code (the menu bar: /settings/performance).
      expect(where(`/settings/${old.id}`), old.id).toBe(old.now);
    }
  });

  it('land every old page on its new page', () => {
    for (const old of OLD) {
      for (const p of old.pages ?? []) {
        const key = `${old.id}/${p.id}`;
        expect(where(`/app/settings/${key}`), key).toBe(OLD_PAGES_NOW[key]);
      }
    }
  });

  it('cover every old id in the map that parseLocation reads, and nothing else', () => {
    const today = new Set<string>(SETTINGS_SECTIONS.map((s) => s.id));
    const moved = OLD.map((o) => o.id).filter((id) => !today.has(id));
    expect(Object.keys(LEGACY_SETTINGS).sort()).toEqual(moved.sort());
  });

  it('send an unknown section or page to Settings or the section first page', () => {
    expect(parseLocation('/app/settings/nothing-here').section).toBeUndefined();
    expect(where('/app/settings/agent/nothing-here')).toBe('flow/behavior');
    expect(where('/app/settings/dictation/nothing-here')).toBe('dictation/speech');
  });
});

describe('the command menu', () => {
  it('has a line for every page of every section', () => {
    const lines = settingsCommands().map((c) => `${c.section}/${c.page}`);
    const pages = SETTINGS_SECTIONS.flatMap((s) => SECTION_PAGES[s.id].map((p) => `${s.id}/${p.id}`));
    expect(lines).toEqual(pages);
    expect(new Set(settingsCommands().map((c) => c.label)).size).toBe(lines.length);
  });

  it('still finds every old page by every word it was found by', () => {
    const missing: string[] = [];
    for (const old of OLD) {
      for (const p of old.pages ?? []) {
        const at = OLD_PAGES_NOW[`${old.id}/${p.id}`]!;
        const have = commandWords(at);
        for (const w of words(`${p.label} ${p.keywords}`)) if (!have.has(w)) missing.push(`"${w}" (${old.id}/${p.id}) should find ${at}`);
      }
    }
    expect(missing).toEqual([]);
  });

  it('still finds every old section by its words, on its new page or on a page its own pages moved to', () => {
    const missing: string[] = [];
    for (const old of OLD) {
      const places = [old.now, ...(old.pages ?? []).map((p) => OLD_PAGES_NOW[`${old.id}/${p.id}`]!)];
      const have = new Set(places.flatMap((at) => [...commandWords(at)]));
      for (const w of words(`${old.label} ${old.command} ${old.keywords}`)) if (!have.has(w)) missing.push(`"${w}" (${old.id}) should find one of ${places.join(', ')}`);
    }
    expect(missing).toEqual([]);
  });

  it('matches old searches with the palette matcher', () => {
    const items = settingsCommands();
    const finds = (query: string, at: string) =>
      items.some((c) => `${c.section}/${c.page}` === at && (fuzzyMatch(query, c.label) || fuzzyMatch(query, c.keywords)));
    expect(finds('keyboard settings', 'general/keyboard')).toBe(true);
    expect(finds('ninja', 'flow/behavior')).toBe(true);
    expect(finds('remote model', 'performance/models')).toBe(true);
    expect(finds('connect an app', 'access/connect')).toBe(true);
    expect(finds('retention', 'privacy/history')).toBe(true);
    expect(finds('feel the notch', 'general/sound')).toBe(true);
  });
});

describe('what moved in 0.3', () => {
  it('still lands from its old address', () => {
    expect(where('/app/settings/dictation/polish')).toBe('performance/polish');
    expect(where('/app/settings/flow/notch')).toBe('flow/behavior');
    expect(where('/app/settings/flow/models')).toBe('performance/models');
    for (const at of Object.values(MOVED_PAGES)) {
      const [section, page] = at.split('/') as [SettingsSection, string];
      expect(SECTION_PAGES[section].map((p) => p.id), at).toContain(page);
    }
    // One home each: What Flow knows under Agent, What Flow can do under Abilities.
    expect(parseLocation('/app/what-flow-knows')).toEqual({ view: 'agent', page: 'knows' });
    expect(parseLocation('/app/agent/about')).toEqual({ view: 'settings', section: 'flow', page: 'abilities' });
  });
});

describe('the sidebar', () => {
  it('lists every Scribe view once, in groups', () => {
    expect(SCRIBE_GROUPS.flat()).toEqual(SCRIBE_VIEWS);
    expect(new Set(SCRIBE_VIEWS)).toEqual(new Set(['home', 'history', 'dictionary', 'snippets', 'smart']));
    expect(SCRIBE_GROUPS.every((g) => g.length > 0)).toBe(true);
  });
});
